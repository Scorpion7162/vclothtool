//! Compare the fitted garment, including material colour and transparent cutouts.
use super::*;
use crate::preview::Preview;
use rayon::prelude::*;

const EDGE: usize = 64;
const CELL: usize = 4;
const GRID: usize = EDGE / CELL;
const TOLERANCE: f32 = 0.012;

struct Sample {
    bounds: [f32; 6],
    views: Vec<View>,
}

struct View {
    cells: Vec<[u8; 4]>,
    totals: [u32; 4],
}

impl View {
    fn new(cells: Vec<[u8; 4]>) -> Self {
        let mut totals = [0; 4];
        for cell in &cells {
            for (sum, &value) in totals.iter_mut().zip(cell) {
                *sum += u32::from(value);
            }
        }
        Self { cells, totals }
    }

    fn possible_match(&self, other: &Self) -> bool {
        // For each cell 2*max(a,b) = a+b+|a-b|. A match requires
        // silhouette <= 0.12*covered, so covered <= (A+B)/1.88.
        // Differences of totals lower-bound the full absolute errors.
        let [r, g, b, alpha] = std::array::from_fn(|i| self.totals[i].abs_diff(other.totals[i]));
        let max_covered = (self.totals[3] + other.totals[3]) * 100 / 188;
        alpha * 100 <= max_covered * 12 && (r + g + b) * 100 <= max_covered * 3 * 12
    }
}

impl Sample {
    fn render(mesh: &Preview) -> Result<Self> {
        ensure!(mesh.has_geometry(), "No geometry");
        let (lo, hi) = mesh.framing_bounds().context("No finite bounds")?;
        let mut views = Vec::new();
        let mut visible = 0u64;
        for yaw in [0., std::f32::consts::FRAC_PI_2, std::f32::consts::PI] {
            progress::checkpoint()?;
            let pixels = mesh.render(yaw, 0.08, 0.95, EDGE, EDGE);
            ensure!(pixels.len() == EDGE * EDGE * 4, "Missing preview");
            let mut cells = vec![[0u32; 4]; GRID * GRID];
            for (n, pixel) in pixels.chunks_exact(4).enumerate() {
                let cell = &mut cells[n / EDGE / CELL * GRID + n % EDGE / CELL];
                visible += u64::from(pixel[3]);
                for (sum, &value) in cell.iter_mut().zip(pixel) {
                    *sum += u32::from(value);
                }
            }
            views.push(View::new(
                cells
                    .into_iter()
                    .map(|cell| cell.map(|v| (v / (CELL * CELL) as u32) as u8))
                    .collect(),
            ));
        }
        ensure!(visible >= 255 * 8, "No visible garment");
        Ok(Self {
            bounds: [lo.x, lo.y, lo.z, hi.x, hi.y, hi.z],
            views,
        })
    }

    fn close(&self, other: &Self) -> bool {
        // Auto-framing hides changes in real size and placement.
        if self
            .bounds
            .iter()
            .zip(other.bounds)
            .any(|(a, b)| (a - b).abs() > TOLERANCE)
        {
            return false;
        }
        let mut views = self.views.iter().zip(&other.views);
        if !views.clone().all(|(a, b)| a.possible_match(b)) {
            return false;
        }
        views.all(|(a, b)| {
            let (mut covered, mut silhouette, mut colour) = (0u32, 0u32, 0u32);
            for (left, right) in a.cells.iter().zip(&b.cells) {
                covered += u32::from(left[3].max(right[3]));
                silhouette += u32::from(left[3].abs_diff(right[3]));
                for i in 0..3 {
                    colour += u32::from(left[i].abs_diff(right[i]));
                }
            }
            // Compare against occupied area so thin accessories cannot match
            // merely because most of both thumbnails is transparent.
            silhouette * 100 <= covered * 12 && colour * 100 <= covered * 3 * 12
        })
    }
}

#[derive(Default)]
struct Colours {
    samples: Vec<(usize, Sample)>,
    skipped: usize,
}

fn colours(item: &Item) -> Result<Colours> {
    progress::checkpoint()?;
    let mut model = crate::preview::Variations::new(Path::new(&item.model))?;
    let mut result = Colours::default();
    let mut seen = BTreeSet::new();
    for (n, path) in item.textures.iter().enumerate() {
        if item.texture_gaps.contains(&n)
            || item.reserved_textures.contains(&n)
            || !seen.insert(path)
        {
            continue;
        }
        progress::checkpoint()?;
        match model
            .load(Some(Path::new(path)))
            .and_then(|view| Sample::render(view))
        {
            Ok(sample) => result.samples.push((n, sample)),
            Err(_) => result.skipped += 1,
        }
    }
    if item.textures.is_empty() {
        result.samples.push((0, Sample::render(model.load(None)?)?));
    }
    Ok(result)
}

struct Cluster {
    anchor: Sample,
    rows: Vec<usize>,
    variations: Vec<usize>,
}

impl Cluster {
    fn finish(self, items: &[Item]) -> Option<Group> {
        if self.rows.len() < 2 {
            return None;
        }
        let examples = self
            .rows
            .iter()
            .zip(&self.variations)
            .take(3)
            .map(|(&row, colour)| {
                if items[row].textures.is_empty() {
                    format!("#{} embedded", row + 1)
                } else {
                    format!("#{} texture {}", row + 1, colour + 1)
                }
            })
            .collect::<Vec<_>>()
            .join(" · ");
        Some((
            self.rows,
            Detail {
                label: format!("{examples} · review only"),
                variations: self.variations,
                examples: Vec::new(),
            },
        ))
    }
}

pub(super) fn scan(items: &[Item]) -> Result<Review> {
    let mut review = Review::default();
    let mut buckets = BTreeMap::new();
    for (row, item) in items.iter().enumerate() {
        progress::checkpoint()?;
        if !item.reserved_drawable {
            buckets
                .entry((&item.gender, &item.slot))
                .or_insert_with(Vec::new)
                .push(row);
        }
    }
    let pool = progress::pool(4)?;
    for rows in buckets.into_values().filter(|rows| rows.len() > 1) {
        // Keep only a representative for each look. Nearby left edges are a
        // necessary condition for the full bounds test, even across cell edges.
        let mut groups: Vec<Cluster> = Vec::new();
        let mut edges: BTreeMap<i32, Vec<usize>> = BTreeMap::new();
        for (batch, chunk) in rows.chunks(8).enumerate() {
            progress::checkpoint()?;
            progress::report(format_args!(
                "Comparing {} · {} of {}",
                items[chunk[0]].slot,
                batch * 8 + 1,
                rows.len()
            ));
            let results = pool.install(|| {
                chunk
                    .par_iter()
                    .map(|&row| colours(&items[row]))
                    .collect::<Vec<_>>()
            });
            for (&row, result) in chunk.iter().zip(results) {
                progress::checkpoint()?;
                let Ok(result) = result else {
                    review.skipped += 1;
                    continue;
                };
                review.skipped += result.skipped;
                for (colour, sample) in result.samples {
                    progress::checkpoint()?;
                    let key = (sample.bounds[0] / TOLERANCE).floor() as i32;
                    let found = edges
                        .range(key.saturating_sub(1)..=key.saturating_add(1))
                        .flat_map(|(_, ids)| ids)
                        .find(|&&id| groups[id].anchor.close(&sample));
                    if let Some(&id) = found {
                        let group = &mut groups[id];
                        if group.rows.last() != Some(&row) {
                            group.rows.push(row);
                            group.variations.push(colour);
                        }
                    } else {
                        edges.entry(key).or_default().push(groups.len());
                        groups.push(Cluster {
                            anchor: sample,
                            rows: vec![row],
                            variations: vec![colour],
                        });
                    }
                }
            }
        }
        review
            .groups
            .extend(groups.into_iter().filter_map(|group| group.finish(items)));
    }
    Ok(review)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview::legacy_mesh::synth::build_synthetic_ydd;

    #[test]
    fn summary_accepts_matches_at_the_exact_silhouette_and_colour_limits() {
        let a = View::new(vec![[0, 0, 0, 88], [0, 0, 0, 100]]);
        let b = View::new(vec![[12, 12, 12, 100], [12, 12, 12, 88]]);
        assert!(a.possible_match(&b));
        let c = View::new(vec![[13, 12, 12, 100], [12, 12, 12, 88]]);
        assert!(!a.possible_match(&c));
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn stepping_looks_updates_the_viewer_and_both_browser_tiles(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let mut studio = Studio::blank(cx.focus_handle());
            for n in 0..2 {
                studio.p.items.push(Item {
                    model: format!("top{n}.ydd"),
                    textures: vec!["a.ytd".into(), "b.ytd".into(), "c.ytd".into()],
                    ..Default::default()
                });
            }
            studio.tools.duplicate_groups = vec![vec![0, 1], vec![0, 1]];
            studio.tools.duplicate_details = [vec![1, 2], vec![2, 0]]
                .into_iter()
                .map(|variations| Detail {
                    label: "Match".into(),
                    variations,
                    examples: Vec::new(),
                })
                .collect();
            for (previous, first, second) in [(false, 2, 0), (true, 1, 2), (true, 2, 0)] {
                studio.tool(Tool::StepDuplicate(previous)).unwrap();
                assert_eq!((studio.index, studio.texture), (0, first));
                assert_eq!(studio.tools.preview_variation(&studio.p.items, 1), second);
                assert_eq!(
                    studio.browser_texture(0),
                    studio.p.items[0].textures.get(first)
                );
                assert_eq!(
                    studio.browser_texture(1),
                    studio.p.items[1].textures.get(second)
                );
            }
            studio.tools.marked_rows = None;
            assert_eq!(studio.browser_texture(0).unwrap(), "c.ytd");
        });
    }

    #[test]
    #[ignore = "Set VCLOTH_RIG_SAMPLE to a textured YDD"]
    fn rendered_colour_respects_variation_gaps() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let model = std::env::var("VCLOTH_RIG_SAMPLE")?;
        let mut rows = Vec::new();
        for (i, colour) in [[240u8, 5, 5, 255], [239, 6, 5, 255], [5, 5, 240, 255]]
            .into_iter()
            .enumerate()
        {
            let source = dir.path().join("source.png");
            let texture = dir.path().join(format!("colour_{i}.ytd"));
            image::RgbaImage::from_pixel(32, 32, image::Rgba(colour)).save(&source)?;
            crate::texture::write_clothing_ytd(&source, "diffuse", &texture)?;
            rows.push(Item {
                model: model.clone(),
                textures: vec!["missing.ytd".into(), texture.display().to_string()],
                texture_gaps: [0].into(),
                ..Default::default()
            });
        }
        let result = scan(&rows)?;
        assert_eq!(result.skipped, 0);
        assert_eq!(result.groups.len(), 1);
        assert_eq!(result.groups[0].0, [0, 1]);
        assert_eq!(result.groups[0].1.variations, [1, 1]);
        let red = rows[0].textures[1].clone();
        let blue = rows[2].textures[1].clone();
        let mut pair = rows[..2].to_vec();
        pair[0].textures.extend([red.clone(), blue.clone()]);
        pair[1].textures = vec![blue.clone(), blue.clone(), "missing.ytd".into(), red];
        pair[1].texture_gaps.clear();
        pair[1].reserved_textures.insert(0);
        let result = scan(&pair)?;
        assert_eq!(result.skipped, 1);
        assert_eq!(result.groups.len(), 2);
        assert_eq!(result.groups[0].0, [0, 1]);
        assert_eq!(result.groups[0].1.variations, [1, 3]);
        assert_eq!(result.groups[1].1.variations, [3, 1]);
        pair[1].gender = "female".into();
        assert!(scan(&pair)?.groups.is_empty());
        Ok(())
    }

    #[test]
    fn compare_shape_and_fit_without_requiring_identical_indices() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut rows = Vec::new();
        for (n, shift) in [0., 0.002, 0.04, 0., 0., 0.].into_iter().enumerate() {
            let path = dir.path().join(format!("{n}.ydd"));
            let mut points = vec![[shift, 0., 0.], [1. + shift, 0., 0.], [shift, 0., 1.]];
            if n == 3 {
                points[2][0] = 1.;
            }
            if n == 1 {
                points.rotate_left(1);
            }
            let lod = (0, points, vec![[0., -1., 0.]; 3], vec![[0, 1, 2]], 0);
            std::fs::write(&path, build_synthetic_ydd(&[lod], Default::default()))?;
            rows.push(Item {
                model: path.display().to_string(),
                gender: if n == 4 { "male" } else { "female" }.into(),
                slot: if n == 5 { "lowr" } else { "jbib" }.into(),
                ..Default::default()
            });
        }
        let result = scan(&rows)?;
        assert_eq!(result.skipped, 0);
        assert_eq!(result.groups.len(), 1);
        assert_eq!(result.groups[0].0, [0, 1]);
        Ok(())
    }
}
