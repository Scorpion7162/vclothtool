//! Pack UV islands and empty bands shared by all LODs, variations and alternate models.
use crate::{
    pack::{Compression, Item},
    preview::{Preview, Resource},
    texture::TextureEditor,
};
use anyhow::{Context, Result, ensure};
use std::{collections::BTreeMap, fs, io::Read, path::Path};

const GRID: usize = 128;
mod atlas;
mod islands;
struct Coverage([u128; GRID]);
impl Coverage {
    fn mark(&mut self, [[left, right], [top, bottom]]: [[usize; 2]; 2]) {
        // Include two guard cells on each side, wrapping at the texture edges.
        let width = (right - left + 5).min(GRID);
        let mask = (u128::MAX >> (GRID - width)).rotate_left(((left + GRID - 2) % GRID) as u32);
        for y in top..=bottom + 4 {
            self.0[(y + GRID - 2) % GRID] |= mask;
        }
    }

    fn layout(self) -> Result<Packing> {
        let columns = self.0.iter().fold(0, |a, b| a | b);
        let axes = [
            Axis::new(std::array::from_fn(|i| columns & (1 << i) != 0)),
            Axis::new(self.0.map(|row| row != 0)),
        ];
        let area = axes[0].cells.len() * axes[1].cells.len();
        let occupied: Vec<_> = self
            .0
            .into_iter()
            .flat_map(|row| (0..GRID).map(move |x| row & (1 << x) != 0))
            .collect();
        if let Some(layout) = islands::plan(&occupied)
            && layout.size().iter().product::<usize>() < area
        {
            return Ok(Packing::Islands(layout));
        }
        ensure!(
            area < GRID * GRID,
            "No unused UV bands or safely movable islands after padding"
        );
        Ok(Packing::Bands(Box::new(axes)))
    }
}
enum Packing {
    Bands(Box<[Axis; 2]>),
    Islands(islands::Layout),
}

struct Axis {
    cells: Vec<usize>,
    offsets: [usize; GRID],
}
impl Axis {
    fn new(used: [bool; GRID]) -> Self {
        let mut cells = Vec::new();
        let mut offsets = [0; GRID];
        for (i, taken) in used.into_iter().enumerate() {
            offsets[i] = cells.len();
            if taken {
                cells.push(i);
            }
        }
        Self { cells, offsets }
    }
    fn project(&self, uv: f32) -> f32 {
        let x = uv * GRID as f32;
        let i = (x as usize).min(GRID - 1);
        (x - i as f32 + self.offsets[i] as f32) / self.cells.len() as f32
    }
    fn lookup(&self, n: u32) -> Vec<u32> {
        (0..n)
            .map(|i| {
                let x = (f64::from(i) + 0.5) * self.cells.len() as f64 / f64::from(n);
                let source = self.cells[x as usize] as f64 + x.fract();
                (source * f64::from(n) / GRID as f64) as u32
            })
            .collect()
    }
}

struct Mesh {
    resource: Resource,
    header: [u8; 16],
    points: Vec<(usize, usize, [f32; 2])>,
}
impl Mesh {
    fn read(path: &Path, mut used: Option<&mut Coverage>) -> Result<Self> {
        let mut header = [0; 16];
        fs::File::open(path)?.read_exact(&mut header)?;
        ensure!(
            header[4..8] == 165u32.to_le_bytes(),
            "UV packing requires Legacy YDD v165"
        );
        let resource = Resource::open(path)?;
        let b = resource.buffers();
        let word = |at| -> Result<usize> { Ok(u32::from_le_bytes(b.read(at)?) as usize) };
        let mut points = Vec::new();
        let mut has_triangles = false;
        let mut total = 0;
        let mut spans = BTreeMap::new();
        let mut indices_end = BTreeMap::new();
        for drawable in b.list(0x30)? {
            for level in 0..4 {
                let slot = drawable + 0x50 + level * 8;
                if b.read::<8>(slot)? == [0; 8] {
                    continue;
                }
                let lod = b.ptr(slot)?;
                if b.short(lod + 8)? == 0 {
                    continue;
                }
                for model in b.list(lod)? {
                    for geo in b.list(model + 8)? {
                        crate::progress::checkpoint()?;
                        let vb = b.ptr(geo + 0x18)?;
                        let ib = b.ptr(geo + 0x38)?;
                        let stride = b.short(vb + 8)?;
                        let count = word(vb + 0x18)?;
                        let indices = word(ib + 8)?;
                        total += count + indices;
                        ensure!(
                            total <= 8_000_000 && indices % 3 == 0 && count > 0,
                            "Invalid or oversized mesh"
                        );
                        let mut base = None;
                        for field in [vb + 0x10, vb + 0x20] {
                            if b.read::<8>(field)? != [0; 8] {
                                let p = b.ptr(field)?;
                                ensure!(
                                    base.is_none_or(|v| v == p),
                                    "Separate vertex streams are unsupported"
                                );
                                base = Some(p);
                            }
                        }
                        let base = base.context("Missing vertex stream")?;
                        let end = count
                            .checked_mul(stride)
                            .and_then(|n| base.checked_add(n))
                            .context("Vertex range overflow")?;
                        ensure!(
                            base >= 64 && end <= resource.1,
                            "Expected a Legacy system-page vertex stream separate from texture storage"
                        );
                        if b.read::<8>(geo + 0x78)? != [0; 8] {
                            ensure!(
                                b.ptr(geo + 0x78)? == base,
                                "Conflicting geometry vertex pointer"
                            );
                        }
                        let layout = b.ptr(vb + 0x30)?;
                        let flags = word(layout)?;
                        let types = u64::from_le_bytes(b.read(layout + 8)?);
                        ensure!(
                            flags & !0xc03e == 0x41 && types & 15 == 6,
                            "Select a garment with a single UV channel"
                        );
                        let mut offset = 0;
                        for k in 0..6 {
                            if flags & (1 << k) != 0 {
                                offset += match (types >> (4 * k)) & 15 {
                                    1 | 2 | 8..=10 => 4,
                                    3 | 5 => 8,
                                    6 => 12,
                                    7 => 16,
                                    _ => anyhow::bail!("Unsupported vertex declaration"),
                                };
                            }
                        }
                        let width = match (types >> 24) & 15 {
                            1 => 2,
                            5 => 4,
                            _ => anyhow::bail!("Unsupported UV format"),
                        };
                        ensure!(offset + 2 * width <= stride, "Short vertex stride");
                        // Only the write pass needs unique vertices. Index directly by
                        // the stream-local vertex ID, even when multiple LODs share it.
                        let layout = (end, stride, offset, width);
                        let (old, seen) = spans.entry(base).or_insert_with(|| {
                            (layout, used.is_none().then(|| vec![false; count]))
                        });
                        ensure!(*old == layout, "Inconsistent shared vertex layouts");
                        let faces = b.ptr(ib + 0x10)?;
                        let face_end = faces + indices * 2;
                        ensure!(
                            faces >= 64 && face_end <= resource.1,
                            "Invalid Legacy index stream"
                        );
                        indices_end
                            .entry(faces)
                            .and_modify(|end: &mut usize| *end = (*end).max(face_end))
                            .or_insert(face_end);
                        has_triangles |= indices != 0;
                        for tri in (0..indices).step_by(3) {
                            if tri.is_multiple_of(12288) {
                                crate::progress::checkpoint()?;
                            }
                            let mut ranges = [[GRID, 0]; 2];
                            for corner in 0..3 {
                                let index = b.short(faces + (tri + corner) * 2)?;
                                ensure!(index < count, "Invalid triangle index");
                                if let Some(seen) = seen.as_mut()
                                    && std::mem::replace(&mut seen[index], true)
                                {
                                    continue;
                                }
                                let at = base + index * stride + offset;
                                let mut uv = [0.; 2];
                                for (axis, v) in uv.iter_mut().enumerate() {
                                    let pos = at + axis * width;
                                    *v = if width == 2 {
                                        half::f16::from_bits(b.short(pos)? as u16).to_f32()
                                    } else {
                                        f32::from_le_bytes(b.read(pos)?)
                                    };
                                    ensure!(
                                        (0.0..=1.0).contains(v),
                                        "Tiled or nonfinite UVs cannot be packed safely"
                                    );
                                    if used.is_some() {
                                        let cell = ((*v * GRID as f32) as usize).min(GRID - 1);
                                        ranges[axis][0] = ranges[axis][0].min(cell);
                                        ranges[axis][1] = ranges[axis][1].max(cell);
                                    }
                                }
                                if used.is_none() {
                                    points.push((at, width, uv));
                                }
                            }
                            if let Some(grid) = used.as_deref_mut() {
                                grid.mark(ranges);
                            }
                        }
                    }
                }
            }
        }
        let mut previous = 0;
        let mut indices = indices_end.into_iter().peekable();
        let mut last_face_end = 0;
        for (start, ((end, ..), _)) in spans {
            ensure!(start >= previous, "Overlapping vertex streams");
            while indices.peek().is_some_and(|(faces, _)| *faces < end) {
                let (_, face_end) = indices.next().unwrap();
                last_face_end = last_face_end.max(face_end);
            }
            ensure!(
                start >= last_face_end,
                "Vertex and triangle buffers overlap"
            );
            previous = end;
        }
        ensure!(has_triangles, "No UV triangles");
        Ok(Self {
            resource,
            header,
            points,
        })
    }
    fn write(mut self, packing: &Packing, path: &Path) -> Result<()> {
        for (at, width, uv) in self.points {
            let packed = match packing {
                Packing::Bands(axes) => [axes[0].project(uv[0]), axes[1].project(uv[1])],
                Packing::Islands(layout) => layout.project(uv),
            };
            for (axis, value) in packed.into_iter().enumerate() {
                let pos = at + axis * width;
                let target = self
                    .resource
                    .0
                    .get_mut(pos..pos + width)
                    .context("UV outside vertex data")?;
                if width == 2 {
                    target.copy_from_slice(&half::f16::from_f32(value).to_le_bytes())
                } else {
                    target.copy_from_slice(&value.to_le_bytes())
                }
            }
        }
        crate::texture::write_resource(path, &self.header, &self.resource.0)
    }
}

fn remap(
    path: &Path,
    out: &Path,
    packing: &Packing,
    optimization: Option<(u32, Compression)>,
) -> Result<usize> {
    let ext = path.extension().context("Missing file type")?;
    if ext.eq_ignore_ascii_case("ytd") {
        let mut header = [0; 8];
        fs::File::open(path)?.read_exact(&mut header)?;
        ensure!(
            &header == b"RSC7\r\0\0\0",
            "UV packing requires Legacy YTD v13"
        );
    } else {
        ensure!(ext.eq_ignore_ascii_case("ydd"), "Expected a YTD or YDD");
    }
    let names = TextureEditor::entries(path)?;
    let count = crate::texture::remap_container(
        path,
        out,
        |original| match packing {
            Packing::Islands(layout) => atlas::remap(original, layout),
            Packing::Bands(axes) => {
                let (w, h) = original.dimensions();
                let x = axes[0].lookup(w);
                let y = axes[1].lookup(h);
                image::RgbaImage::from_fn(w, h, |i, j| {
                    *original.get_pixel(x[i as usize], y[j as usize])
                })
            }
        },
        optimization,
    )?;
    ensure!(
        TextureEditor::entries(out)? == names,
        "Texture name table changed"
    );
    Ok(count)
}

pub(crate) fn repack(item: &Item, destination: &Path) -> Result<Item> {
    repack_with(item, destination, None)
}

pub(crate) fn repack_optimized(
    item: &Item,
    destination: &Path,
    limit: u32,
    compression: Compression,
) -> Result<Item> {
    ensure!(matches!(limit, 512 | 1024 | 2048), "Invalid texture limit");
    repack_with(item, destination, Some((limit, compression)))
}

fn repack_with(
    item: &Item,
    destination: &Path,
    optimization: Option<(u32, Compression)>,
) -> Result<Item> {
    ensure!(!item.reserved_drawable, "Choose a filled drawable");
    let destination = std::path::absolute(destination)?;
    ensure!(
        !destination.try_exists()?,
        "Choose a new UV output directory"
    );
    let parent = destination.parent().context("Missing output parent")?;
    let stage = tempfile::tempdir_in(parent)?;
    let scratch = tempfile::tempdir_in(parent)?;
    let mut used = Coverage([0; GRID]);
    let mut result = item.clone();
    let mut assets = Vec::new();
    for (i, model) in std::iter::once(&mut result.model)
        .chain(result.alternates.iter_mut())
        .enumerate()
    {
        let path = Path::new(model);
        ensure!(
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("ydd")),
            "Expected a YDD model"
        );
        let copy = scratch.path().join(format!("source-{i}.ydd"));
        fs::copy(path, &copy)?;
        let mut stats = BTreeMap::new();
        for lod in Preview::lod_stats(&copy)? {
            let preview = Preview::load_at(&copy, None, Some(lod.level), 0)?;
            ensure!(
                preview.uv_materials().is_empty(),
                "Animated UVs are unsupported"
            );
            stats.insert(lod.level, preview.mesh_stats());
        }
        Mesh::read(&copy, Some(&mut used))?;
        assets.push((copy, stats));
        *model = destination
            .join(format!("model-{i}.ydd"))
            .to_str()
            .context("Expected UTF-8 path")?
            .to_owned();
    }
    let packing = used.layout()?;
    let mut maps = 0;
    for (i, (path, stats)) in assets.iter().enumerate() {
        let mesh = Mesh::read(path, None)?;
        let packed = scratch.path().join(format!("packed-{i}.ydd"));
        mesh.write(&packing, &packed)?;
        let out = stage.path().join(format!("model-{i}.ydd"));
        maps += remap(&packed, &out, &packing, optimization)?;
        for level in Preview::lod_stats(&out)? {
            let before = stats.get(&level.level).context("Unexpected packed LOD")?;
            let after = Preview::load_at(&out, None, Some(level.level), 0)?.mesh_stats();
            ensure!(
                after.triangles > 0
                    && after.triangles == before.triangles
                    && after.vertices == before.vertices
                    && after.bounds == before.bounds
                    && after.degenerate_uv_triangles == before.degenerate_uv_triangles
                    && after.missing_uv_triangles == 0
                    && after.out_of_bounds_uv_triangles == 0,
                "Repacking changed geometry or UV integrity at LOD {}",
                level.level
            );
        }
    }
    for (i, texture) in result.textures.iter_mut().enumerate() {
        ensure!(
            Path::new(texture)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("ytd")),
            "Expected a YTD variation"
        );
        let name = format!("variation-{i}.ytd");
        let n = remap(
            Path::new(texture),
            &stage.path().join(&name),
            &packing,
            optimization,
        )?;
        ensure!(n > 0, "Empty variation dictionary");
        maps += n;
        *texture = destination
            .join(name)
            .to_str()
            .context("Expected UTF-8 path")?
            .to_owned();
    }
    ensure!(maps > 0, "No linked texture maps found");
    crate::progress::checkpoint()?;
    crate::project::publish_directory(stage.path(), &destination)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_coverage_selects_islands_and_respects_wrapping() -> Result<()> {
        let mut grid = Coverage([0; GRID]);
        grid.mark([[10, 19], [10, 19]]);
        grid.mark([[80, 89], [80, 89]]);
        let Packing::Islands(layout) = grid.layout()? else {
            panic!("expected two packed islands")
        };
        assert_eq!(layout.size().iter().product::<usize>(), 392);
        let mut edge = Coverage([0; GRID]);
        edge.mark([[0, 1], [10, 15]]);
        edge.mark([[80, 89], [80, 89]]);
        assert!(edge.0[8] & (1 << 127) != 0);
        assert!(matches!(edge.layout()?, Packing::Bands(_)));
        Ok(())
    }

    #[test]
    fn compact_disjoint_islands_preserves_texel_correspondence() {
        let mut used = [false; GRID];
        used[8..32].fill(true);
        used[88..96].fill(true);
        let axis = Axis::new(used);
        let lookup = axis.lookup(512);
        for (target, &original) in lookup.iter().enumerate() {
            let uv = (target as f32 + 0.5) / 512.;
            let source = (original as f32 + 0.5) / 512.;
            assert!((axis.project(source) - uv).abs() < 0.005);
        }
        assert_eq!(lookup[0], 32);
        assert_eq!(lookup[384], 352);
        let identity = Axis::new([true; GRID]);
        assert_eq!(identity.lookup(129), (0..129).collect::<Vec<_>>());
        assert_eq!(identity.project(1.), 1.);
    }

    #[test]
    fn invalid_optimization_limit_precedes_source_io() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let out = tmp.path().join("optimized");
        let error =
            repack_optimized(&Item::default(), &out, 513, Compression::AutoAlpha).unwrap_err();
        assert_eq!(error.to_string(), "Invalid texture limit");
        assert!(!out.exists());
        Ok(())
    }

    #[test]
    fn invalid_source_leaves_no_output() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("bad.ydd");
        fs::write(&path, [0; 16])?;
        let item = Item {
            model: path.display().to_string(),
            ..Default::default()
        };
        let out = tmp.path().join("repacked");
        assert!(repack(&item, &out).is_err());
        assert!(!out.exists());
        assert_eq!(fs::read(path)?, vec![0; 16]);
        Ok(())
    }

    #[test]
    #[ignore = "Requires VCLOTH_SAMPLE with single-UV Legacy jbib_000 clothing"]
    fn real_uv_repack() -> Result<()> {
        let sample = std::env::var("VCLOTH_SAMPLE")?;
        let (items, _) = crate::pack::scan_paths(&[sample.into()], "female")?;
        let mut item = items
            .into_iter()
            .find(|i| i.index == 0 && i.textures.len() >= 2)
            .context("Missing sample")?;
        item.textures.truncate(2);
        let tmp = tempfile::tempdir()?;
        let path = Path::new(&item.model);
        let original = fs::read(path)?;
        let result = repack(&item, &tmp.path().join("out"))?;
        assert_eq!(original, fs::read(path)?);
        let mut renders = Vec::new();
        for (old, new) in item.textures.iter().zip(&result.textures) {
            let old = Preview::load(path, Some(Path::new(old)))?.render(0., 0., 1., 256, 256);
            let new = Preview::load(Path::new(&result.model), Some(Path::new(new)))?
                .render(0., 0., 1., 256, 256);
            let mut error = 0_u64;
            let mut visible = 0_u64;
            for (a, b) in old.as_chunks::<4>().0.iter().zip(new.as_chunks::<4>().0) {
                if a[3] != 0 || b[3] != 0 {
                    visible += 1;
                    error += a
                        .iter()
                        .zip(b)
                        .map(|(&x, &y)| u64::from(x.abs_diff(y)))
                        .sum::<u64>();
                }
            }
            ensure!(
                visible > 0 && error < visible * 4 * 12,
                "UV remap exceeded pixel tolerance ({error} total error over {visible} visible pixels)"
            );
            renders.push(new);
        }
        assert!(renders[0] != renders[1]);
        let optimized = repack_optimized(
            &item,
            &tmp.path().join("optimized"),
            512,
            Compression::AutoAlpha,
        )?;
        for (source, output) in std::iter::once((&item.model, &optimized.model))
            .chain(item.alternates.iter().zip(&optimized.alternates))
            .chain(item.textures.iter().zip(&optimized.textures))
        {
            let output = Path::new(output);
            let names = TextureEditor::entries(Path::new(source))?;
            assert_eq!(TextureEditor::entries(output)?, names);
            for entry in 0..names.len() {
                let editor = TextureEditor::open_entry(output, entry)?;
                let (w, h) = editor.original().dimensions();
                assert!(w.max(h) <= 512);
            }
        }
        for texture in &optimized.textures {
            let view = Preview::load(Path::new(&optimized.model), Some(Path::new(texture)))?;
            assert!(view.has_geometry());
        }
        assert_eq!(original, fs::read(path)?);
        Ok(())
    }
}
