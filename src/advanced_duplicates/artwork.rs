//! Compare decoded top-level RGBA, independent of dictionary name or compression.
use super::*;
use crate::texture::{TextureEditor, comparison_entries};
use image::RgbaImage;

#[derive(Clone, Copy, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum Source {
    Model,
    Alternate(usize),
    Texture(usize),
}

#[derive(serde::Serialize)]
pub(crate) struct Example {
    item: usize,
    source: Source,
    entry: usize,
    name: String,
}

#[derive(Default)]
struct Matches {
    rows: BTreeSet<usize>,
    examples: Vec<Example>,
    count: usize,
}

impl Matches {
    fn add(&mut self, item: usize, source: Source, entry: usize, name: &str) {
        self.rows.insert(item);
        self.count += 1;
        if self.examples.len() < 3 {
            self.examples.push(Example {
                item,
                source,
                entry,
                name: name.chars().take(44).collect(),
            });
        }
    }
    fn group(self, label: &str) -> Option<Group> {
        (self.count > 1).then(|| {
            let examples = self
                .examples
                .iter()
                .map(|example| {
                    let source = match example.source {
                        Source::Model => "model".to_owned(),
                        Source::Alternate(i) => format!("alt {}", i + 1),
                        Source::Texture(i) => format!("var {}", i + 1),
                    };
                    let name = format!("[{}] {}", example.entry + 1, example.name);
                    format!(
                        "#{} {source} {}",
                        example.item + 1,
                        name.chars().take(44).collect::<String>()
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            (
                self.rows.into_iter().collect(),
                Detail {
                    label: format!("{label} · {} entries · {examples}", self.count),
                    examples: self.examples,
                    variations: Vec::new(),
                },
            )
        })
    }
}

fn pixels(image: &RgbaImage) -> Hash {
    let mut digest = Sha256::new();
    digest.update(image.width().to_le_bytes());
    digest.update(image.height().to_le_bytes());
    digest.update(image.as_raw());
    digest.finalize().into()
}

// All members must match the representative. Avoid chains where the two
// extremes are visibly different. The mean bounds the mean absolute error.
struct Sample {
    rgba: Vec<u8>,
    mean: u8,
    totals: [u32; 4],
    visible: Option<Box<Visible>>,
}

// A straight RGBA thumbnail dilutes the colour of a small mark with its
// transparent surroundings. Accumulate colour before downsampling instead.
// Keep full precision for coverage so even a single texel survives.
struct Visible {
    cells: [([u8; 3], f32); 144],
    coverage: f32,
}

impl Visible {
    fn new(image: &RgbaImage) -> Self {
        let (w, h) = (image.width() as usize, image.height() as usize);
        let mut cells = [([0; 3], 0.); 144];
        let mut coverage = 0.;
        for (i, (colour, weight)) in cells.iter_mut().enumerate() {
            let (x, y) = (i % 12, i / 12);
            let (left, top) = (x * w / 12, y * h / 12);
            let right = ((x + 1) * w / 12).max(left + 1);
            let bottom = ((y + 1) * h / 12).max(top + 1);
            let mut sum = [0u64; 3];
            let mut alpha = 0u64;
            for row in top..bottom {
                let start = (row * w + left) * 4;
                for p in image.as_raw()[start..start + (right - left) * 4].chunks_exact(4) {
                    let a = u64::from(p[3]);
                    if a != 0 {
                        alpha += a;
                        for j in 0..3 {
                            sum[j] += u64::from(p[j]) * a;
                        }
                    }
                }
            }
            if alpha > 0 {
                *colour = sum.map(|v| ((v + alpha / 2) / alpha) as u8);
                *weight = alpha as f32 / ((bottom - top) * (right - left)) as f32;
                coverage += *weight;
            }
        }
        Self { cells, coverage }
    }

    fn close(&self, other: &Self) -> bool {
        let budget = 32. * self.coverage.max(other.coverage);
        if (self.coverage - other.coverage).abs() * 255. > budget {
            return false;
        }
        let mut error = 0.;
        for ((a, wa), (b, wb)) in self.cells.iter().zip(&other.cells) {
            error += (wa - wb).abs() * 255.;
            let shared = wa.min(*wb);
            if shared > 0. {
                for j in 0..3 {
                    error += f32::from(a[j].abs_diff(b[j])) * shared;
                }
            }
            if error > budget {
                return false;
            }
        }
        true
    }
}

impl Sample {
    fn new(image: &RgbaImage) -> Self {
        let rgba = image::imageops::thumbnail(image, 12, 12).into_raw();
        let mut totals = [0u32; 4];
        for pixel in rgba.chunks_exact(4) {
            for (total, &value) in totals.iter_mut().zip(pixel) {
                *total += u32::from(value);
            }
        }
        let mean = (totals.iter().sum::<u32>() / rgba.len() as u32) as u8;
        // Opaque thumbnails have no transparent padding to dilute the RGB.
        let visible = (totals[3] < 144 * 255).then(|| Box::new(Visible::new(image)));
        Self { rgba, mean, totals, visible }
    }
    fn close(&self, other: &Self) -> bool {
        // Different colours can share a mean. Channel totals cheaply bound
        // the full error before walking every thumbnail in a large bucket.
        let budget = 8 * self.rgba.len() as u32;
        let lower: u32 = self
            .totals
            .iter()
            .zip(other.totals)
            .map(|(&a, b)| a.abs_diff(b))
            .sum();
        let coverage = self.totals[3].max(other.totals[3]);
        let visible_budget = 8 * 4 * coverage;
        if lower > budget || self.totals[3].abs_diff(other.totals[3]) * 255 > visible_budget {
            return false;
        }
        // Shared empty space must not drown out a different logo or cutout.
        // Keep the original RGBA check for hidden RGB and material maps.
        let mut error = 0;
        let mut visible_error = 0;
        for (a, b) in self.rgba.chunks_exact(4).zip(other.rgba.chunks_exact(4)) {
            let rgb = (0..3).map(|i| u32::from(a[i].abs_diff(b[i]))).sum::<u32>();
            let alpha = u32::from(a[3].abs_diff(b[3]));
            error += rgb + alpha;
            visible_error += rgb * u32::from(a[3].max(b[3])) + alpha * 255;
            if error > budget || visible_error > visible_budget {
                return false;
            }
        }
        match (&self.visible, &other.visible) {
            (Some(a), Some(b)) => a.close(b),
            _ => true,
        }
    }
}

#[derive(Default)]
struct Index {
    exact: HashMap<Hash, usize>,
    means: BTreeMap<u8, Vec<(Sample, usize)>>,
    groups: Vec<Matches>,
}

impl Index {
    #[cfg(test)]
    fn insert(&mut self, image: &RgbaImage, kind: Kind) -> usize {
        self.insert_hashed(image, kind, pixels(image))
    }

    fn insert_hashed(&mut self, image: &RgbaImage, kind: Kind, key: Hash) -> usize {
        if let Some(&index) = self.exact.get(&key) {
            return index;
        }
        let mut index = self.groups.len();
        if kind == Kind::Visual {
            let sample = Sample::new(image);
            let range = sample.mean.saturating_sub(8)..=sample.mean.saturating_add(8);
            if let Some((_, group)) = self
                .means
                .range(range)
                .flat_map(|(_, group)| group)
                .find(|(other, _)| sample.close(other))
            {
                index = *group;
            } else {
                self.means
                    .entry(sample.mean)
                    .or_default()
                    .push((sample, index));
            }
        }
        if index == self.groups.len() {
            self.groups.push(Matches::default());
        }
        self.exact.insert(key, index);
        index
    }
}

pub(super) fn scan(items: &[Item], kind: Kind) -> Result<Review> {
    let mut files = BTreeMap::new();
    for (i, item) in items
        .iter()
        .enumerate()
        .filter(|(_, item)| !item.reserved_drawable)
    {
        progress::checkpoint()?;
        let sources = std::iter::once((&item.model, Source::Model))
            .chain(
                item.alternates
                    .iter()
                    .enumerate()
                    .map(|(n, path)| (path, Source::Alternate(n))),
            )
            .chain(
                item.textures
                    .iter()
                    .enumerate()
                    .filter(|(n, _)| {
                        !item.texture_gaps.contains(n) && !item.reserved_textures.contains(n)
                    })
                    .map(|(n, path)| (path, Source::Texture(n))),
            );
        for (path, source) in sources {
            files
                .entry(path)
                .or_insert_with(BTreeMap::new)
                .entry(item.gender.as_str())
                .or_insert_with(Vec::new)
                .push((i, source));
        }
    }
    // Decode each path once. Keep both exact hashes and visual representatives
    // separate, even when the very same file is used by two genders.
    let mut indexes = BTreeMap::new();
    let mut skipped = 0;
    let total = files.len();
    for (n, (path, uses)) in files.into_iter().enumerate() {
        progress::checkpoint()?;
        progress::report(format_args!("Comparing texture file {} of {total}", n + 1));
        let path = Path::new(path);
        let standalone = path.extension().is_some_and(|ext| {
            ["png", "jpg", "jpeg", "dds"]
                .iter()
                .any(|&s| ext.eq_ignore_ascii_case(s))
        });
        let mut compare = |entry: usize, name: &str, image: Result<RgbaImage>| {
            let Ok(image) = image else {
                skipped += 1;
                return;
            };
            if image.width() == 0 || image.height() == 0 {
                skipped += 1;
                return;
            }
            let key = pixels(&image);
            for (&gender, rows) in &uses {
                let index = indexes.entry(gender).or_insert_with(Index::default);
                let id = index.insert_hashed(&image, kind, key);
                for (row, source) in rows {
                    index.groups[id].add(*row, *source, entry, name);
                }
            }
        };
        if standalone {
            compare(0, "", TextureEditor::variation_pixels(path));
        } else if let Ok(entries) = comparison_entries(path) {
            progress::checkpoint()?;
            for (entry, (name, image)) in entries.enumerate() {
                compare(entry, &name, image);
                progress::checkpoint()?;
            }
        } else {
            skipped += 1;
        }
    }
    let label = if kind == Kind::Visual {
        "Similar texture thumbnails · review only"
    } else {
        "Identical RGBA pixels and dimensions"
    };
    Ok(Review {
        groups: indexes
            .into_values()
            .flat_map(|index| index.groups)
            .filter_map(|group| group.group(label))
            .collect(),
        skipped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn downsampling_preserves_sparse_colour_and_coverage() {
        for (size, edge) in [(96, 2), (384, 1)] {
            let mut index = Index::default();
            let mark = |x, colour| {
                let mut image = RgbaImage::new(size, size);
                for dx in 0..edge {
                    for dy in 0..edge {
                        image.put_pixel(x + dx, 1 + dy, image::Rgba(colour));
                    }
                }
                image
            };
            for (x, colour, expected) in [
                (1, [255, 0, 0, 255], 0),
                (1, [251, 2, 2, 255], 0),
                (1, [0, 0, 255, 255], 1),
                (1, [0, 0, 0, 255], 2),
                (size / 2, [0, 0, 0, 255], 3),
                (1, [0, 0, 0, 0], 4),
            ] {
                assert_eq!(index.insert(&mark(x, colour), Kind::Visual), expected);
            }
        }
    }

    #[test]
    fn transparent_data_maps_still_compare_rgb() {
        let map = |r| RgbaImage::from_pixel(96, 96, image::Rgba([r, 128, 255, 0]));
        let mut index = Index::default();
        assert_eq!(index.insert(&map(5), Kind::Visual), 0);
        assert_eq!(index.insert(&map(7), Kind::Visual), 0);
        assert_eq!(index.insert(&map(250), Kind::Visual), 1);
    }

    #[test]
    fn sparse_artwork_keeps_different_colours_and_cutouts_separate() {
        let mut visual = Index::default();
        let logo = |x, colour| {
            let mut image = RgbaImage::new(12, 12);
            image.put_pixel(x, 3, image::Rgba(colour));
            image
        };
        for (x, colour, group) in [
            (1, [255, 0, 0, 255], 0),
            (1, [250, 3, 2, 255], 0),
            (1, [0, 0, 255, 255], 1),
            (9, [255, 0, 0, 255], 2),
            (1, [255, 0, 0, 0], 3),
        ] {
            assert_eq!(visual.insert(&logo(x, colour), Kind::Visual), group);
        }
    }

    #[test]
    fn near_matches_are_distinct_from_exact_and_respect_alpha() {
        let mut visual = Index::default();
        let mut exact = Index::default();
        let image = |r, a| RgbaImage::from_pixel(24, 24, image::Rgba([r, 20, 10, a]));
        for (i, (r, a, group)) in [(30, 255, 0), (33, 255, 0), (33, 0, 1), (200, 255, 2)]
            .into_iter()
            .enumerate()
        {
            assert_eq!(visual.insert(&image(r, a), Kind::Visual), group);
            assert_eq!(exact.insert(&image(r, a), Kind::Entries), i);
        }
    }

    #[test]
    fn shared_files_and_similar_pixels_never_link_different_genders() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let asset = |name, red| -> Result<String> {
            let path = dir.path().join(name);
            RgbaImage::from_pixel(24, 24, image::Rgba([red, 20, 10, 255])).save(&path)?;
            Ok(path.display().to_string())
        };
        let shared = asset("shared.png", 30)?;
        let near = asset("near.png", 33)?;
        let row = |gender: &str, texture: &String| Item {
            gender: gender.into(),
            textures: vec![texture.clone()],
            ..Default::default()
        };
        let items = [
            row("male", &shared),
            row("female", &shared),
            row("male", &near),
            row("female", &near),
            row("male", &shared),
            row("female", &shared),
        ];
        for kind in [Kind::Entries, Kind::Visual] {
            assert!(scan(&items[..2], kind)?.groups.is_empty());
            let mut groups: Vec<_> = scan(&items, kind)?
                .groups
                .into_iter()
                .map(|g| g.0)
                .collect();
            groups.sort();
            if kind == Kind::Entries {
                assert_eq!(groups, [vec![0, 4], vec![1, 5]]);
            } else {
                assert_eq!(groups, [vec![0, 2, 4], vec![1, 3, 5]]);
            }
        }
        Ok(())
    }

    #[test]
    fn comparison_entries_use_one_snapshot_and_match_individual_opens() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("multi.ytd");
        crate::texture::dictionary_fixture(&path, false, *b"DXT1", 4, 96)?;
        let entries = comparison_entries(&path)?;
        let names = TextureEditor::entries(&path)?;
        let expected = (0..names.len())
            .map(|i| crate::texture::comparison_image(&path, i))
            .collect::<Result<Vec<_>>>()?;
        std::fs::remove_file(&path)?;
        let mut count = 0;
        for (i, (name, image)) in entries.enumerate() {
            assert_eq!(name, names[i]);
            assert_eq!(image?, expected[i]);
            count += 1;
        }
        assert_eq!(count, 2);
        Ok(())
    }

    #[test]
    fn shared_dictionary_inspects_every_entry_even_within_a_row() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("shared.ytd");
        crate::texture::dictionary_fixture(&path, false, *b"DXT1", 4, 96)?;
        let item = Item {
            textures: vec![path.display().to_string(); 2],
            ..Default::default()
        };
        let result = scan(&[item], Kind::Entries)?;
        assert_eq!(result.groups.len(), 2);
        assert!(result.groups.iter().all(|(rows, _)| rows == &[0]));
        Ok(())
    }
}
