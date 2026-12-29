use super::*;
use std::{
    collections::btree_map::Entry,
    fs::File,
    io::{BufRead, BufReader, BufWriter, Write},
};

fn index(token: &str, len: usize) -> Result<usize> {
    let i = token.parse::<i64>()?;
    let idx = if i < 0 { len as i64 + i } else { i - 1 };
    ensure!(idx >= 0 && idx < len as i64, "Invalid OBJ index");
    Ok(idx as usize)
}

fn number(token: Option<&str>) -> Result<f32> {
    let x = token.context("Missing OBJ coordinate")?.parse::<f32>()?;
    ensure!(x.is_finite() && x.abs() < 1e12, "Invalid OBJ coordinate");
    Ok(x)
}

fn stage_texture(target: &Path, texture: &Texture) -> Result<tempfile::NamedTempFile> {
    ensure!(
        !target.try_exists()?,
        "Texture already exists. Choose a new OBJ name"
    );
    let parent = target.parent().context("Missing output directory")?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    image::write_buffer_with_format(
        &mut file,
        &texture.data,
        texture.w as u32,
        texture.h as u32,
        image::ExtendedColorType::Rgba8,
        image::ImageFormat::Png,
    )?;
    Ok(file)
}

impl Preview {
    pub(crate) fn mesh_sections(
        &self,
    ) -> impl Iterator<Item = (usize, Option<usize>, Option<usize>, usize, usize)> + '_ {
        self.sections.iter().enumerate().map(move |(index, s)| {
            let first = index.checked_sub(1).map_or(0, |i| self.sections[i].end);
            let slot = self
                .surfaces
                .get(first)
                .and_then(|surface| surface.shader_slot);
            (s.drawable, s.shader, slot, first, s.end - first)
        })
    }

    pub(crate) fn mesh_vertices(
        &self,
    ) -> impl ExactSizeIterator<Item = ([f32; 3], [f32; 3], Option<[f32; 2]>)> + '_ {
        self.vertices
            .iter()
            .enumerate()
            .map(|(i, &[x, y, z, u, v])| {
                ([x, y, z], self.normals[i], self.has_uv[i].then_some([u, v]))
            })
    }

    pub(crate) fn mesh_triangles(&self) -> &[[u32; 3]] {
        &self.triangles
    }

    pub(crate) fn fallback_texture_entry(&self) -> Option<usize> {
        self.fallback_entry
    }

    pub(crate) fn uv_texture(path: &Path, entry: usize) -> Result<image::RgbaImage> {
        if !is_image(path) {
            return crate::texture::comparison_image(path, entry);
        }
        let texture = Texture::load_at(path, entry)?;
        image::RgbaImage::from_raw(
            texture.w as u32,
            texture.h as u32,
            std::sync::Arc::unwrap_or_clone(texture.data),
        )
        .context("Invalid texture dimensions")
    }

    // Geometry exchange only. Explicitly supplied textures avoid following external MTL paths.
    pub(super) fn load_obj(path: &Path, texture: Option<&Path>, entry: usize) -> Result<Self> {
        let file = File::open(path)?;
        const MAX_BYTES: u64 = 128 << 20;
        ensure!(file.metadata()?.len() <= MAX_BYTES, "OBJ too large");
        let mut reader = BufReader::new(file).take(MAX_BYTES + 1);
        let mut line = String::new();
        let mut positions = Vec::new();
        let mut normals = Vec::new();
        let mut coords = Vec::new();
        let mut mesh = Self::default();
        let mut lines = 0usize;
        loop {
            if lines.is_multiple_of(8192) {
                crate::progress::checkpoint()?;
            }
            lines += 1;
            line.clear();
            if reader.read_line(&mut line)? == 0 {
                break;
            }
            ensure!(reader.limit() != 0, "OBJ too large");
            let mut fields = line.split('#').next().unwrap().split_whitespace();
            match fields.next() {
                Some(kind @ ("v" | "vn")) => {
                    let target = if kind == "vn" {
                        &mut normals
                    } else {
                        &mut positions
                    };
                    ensure!(target.len() < 2_000_000, "OBJ too large");
                    target.push([
                        number(fields.next())?,
                        number(fields.next())?,
                        number(fields.next())?,
                    ]);
                }
                Some("vt") => {
                    ensure!(coords.len() < 2_000_000, "OBJ too large");
                    coords.push([number(fields.next())?, 1. - number(fields.next())?]);
                }
                Some("f") => {
                    let start = mesh.vertices.len() as u32;
                    for token in fields {
                        ensure!(mesh.vertices.len() < 2_000_000, "OBJ too large");
                        let mut parts = token.split('/');
                        let [x, y, z] = positions[index(parts.next().unwrap(), positions.len())?];
                        let uv = match parts.next() {
                            Some(i) if !i.is_empty() => Some(coords[index(i, coords.len())?]),
                            _ => None,
                        };
                        let [u, v] = uv.unwrap_or([0.; 2]);
                        mesh.has_uv.push(uv.is_some());
                        mesh.normals.push(match parts.next() {
                            Some(i) if !i.is_empty() => normals[index(i, normals.len())?],
                            _ => [0.; 3],
                        });
                        let id = mesh.vertices.len() as u32;
                        mesh.vertices.push([x, y, z, u, v]);
                        if id >= start + 2 {
                            mesh.triangles.push([start, id - 1, id]);
                        }
                    }
                    ensure!(
                        mesh.vertices.len() >= start as usize + 3,
                        "Incomplete OBJ face"
                    );
                }
                _ => {}
            }
        }
        ensure!(!mesh.triangles.is_empty(), "Empty OBJ");
        mesh.sections.push(super::Section {
            end: mesh.triangles.len(),
            ..Default::default()
        });
        // Release parsing buffers before allocating the decoded texture.
        drop((positions, normals, coords, line, reader));
        mesh.texture = load_mesh_texture(texture, entry)?;
        Ok(mesh)
    }

    pub fn export_obj(&self, path: &Path) -> Result<()> {
        ensure!(!self.vertices.is_empty(), "Select a mesh");
        ensure!(
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("obj")),
            "Choose an OBJ file"
        );
        let stem = path
            .file_stem()
            .context("Missing OBJ name")?
            .to_string_lossy()
            .replace(|c: char| !c.is_ascii_alphanumeric(), "_");
        let mtl = format!("{stem}.mtl");
        let parent = path.parent().context("Missing output directory")?;
        let mtl_path = path.with_file_name(&mtl);
        ensure!(
            !mtl_path.try_exists()?,
            "Choose a new filename for the material library"
        );
        let mut material = BufWriter::new(tempfile::NamedTempFile::new_in(parent)?);
        let mut obj = BufWriter::new(tempfile::NamedTempFile::new_in(parent)?);
        let mut sidecars = Vec::new();
        writeln!(obj, "mtllib {mtl}")?;
        let mut offset = 1u32;
        for (i, part) in self.layers().enumerate() {
            crate::progress::checkpoint()?;
            crate::progress::report(format_args!(
                "Exporting OBJ layer {} of {}",
                i + 1,
                self.parts.len() + 1
            ));
            writeln!(obj, "o part_{i}")?;
            for (vertex, p) in part.positions().enumerate() {
                if vertex.is_multiple_of(8192) {
                    crate::progress::checkpoint()?;
                }
                writeln!(obj, "v {} {} {}", p.x, p.y, p.z)?;
            }
            for &[_, _, _, u, v] in &part.vertices {
                writeln!(obj, "vt {u} {}", 1. - v)?;
            }
            let mut names = BTreeMap::new();
            let mut active = None;
            for (face, tri) in part.triangles.iter().enumerate() {
                if face.is_multiple_of(8192) {
                    crate::progress::checkpoint()?;
                }
                let surface = part.surfaces.get(face).copied().unwrap_or_default();
                let diffuse = part.diffuse_map(surface);
                // The layer stays borrowed throughout export. Reuse each resolved
                // diffuse map even when its faces are interleaved with another.
                let key = diffuse.map(std::ptr::from_ref);
                if active != Some(key) {
                    let n = names.len();
                    let name = match names.entry(key) {
                        Entry::Occupied(e) => e.into_mut(),
                        Entry::Vacant(e) => {
                            let id = if n == 0 {
                                i.to_string()
                            } else {
                                format!("{i}_{n}")
                            };
                            let [r, g, b] = part.tint;
                            writeln!(material, "newmtl part_{id}\nKd {r} {g} {b}")?;
                            if let Some(t) = diffuse {
                                let tex = format!("{stem}_{id}.png");
                                let target = path.with_file_name(&tex);
                                sidecars.push((stage_texture(&target, t)?, target));
                                writeln!(material, "map_Kd {tex}")?;
                            }
                            e.insert(id)
                        }
                    };
                    writeln!(obj, "usemtl part_{name}")?;
                    active = Some(key);
                }
                write!(obj, "f")?;
                for &id in tri {
                    let index = id + offset;
                    write!(obj, " {index}")?;
                    if part.has_uv.get(id as usize) == Some(&true) {
                        write!(obj, "/{index}")?;
                    }
                }
                writeln!(obj)?;
            }
            offset += part.vertices.len() as u32;
        }
        sidecars.push((material.into_inner()?, mtl_path));
        let obj = obj.into_inner()?;
        // Only take ownership of newly published files. A failed sidecar or
        // final OBJ rename drops these guards and leaves existing files alone.
        let mut published = Vec::new();
        for (file, target) in sidecars {
            file.persist_noclobber(&target)?;
            published.push(tempfile::TempPath::try_from_path(target)?);
        }
        obj.persist(path)?;
        for mut file in published {
            file.disable_cleanup(true);
        }
        Ok(())
    }
}

#[test]
fn obj_stream_handles_long_lines_crlf_and_unterminated_faces() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("stream.obj");
    std::fs::write(
        &input,
        format!(
            "#{}\r\nv 0 0 0\r\nv 1 0 0\r\nv 0 1 0\r\n vn 0 0 1\r\nf 1//1 2//1 3//1",
            "a".repeat(100_000)
        ),
    )?;
    let mesh = Preview::load_obj(&input, None, 0)?;
    assert_eq!(mesh.triangles, [[0, 1, 2]]);
    assert_eq!(mesh.normals, [[0., 0., 1.]; 3]);
    File::options()
        .write(true)
        .open(&input)?
        .set_len((128 << 20) + 1)?;
    assert!(Preview::load_obj(&input, None, 0).is_err());
    Ok(())
}

#[test]
fn obj_uses_mapped_diffuse_per_face_and_honors_override() -> Result<()> {
    use super::materials::{Material, Source, Surface};
    let dir = tempfile::tempdir()?;
    let mut mesh = viewport_triangle();
    mesh.texture = None;
    mesh.triangles = vec![[0, 1, 2]; 3];
    mesh.surfaces = [1, 0, 1]
        .map(|i| Surface {
            diffuse: Some(i),
            ..Default::default()
        })
        .into();
    let pixel = |red| image::RgbaImage::from_pixel(1, 1, image::Rgba([red, 0, 0, 255]));
    mesh.materials = [10, 20]
        .into_iter()
        .enumerate()
        .map(|(i, red)| Material {
            source: Source::Embedded(i),
            texture: Preview::image_texture(pixel(red)).unwrap(),
        })
        .collect();
    let path = dir.path().join("maps.obj");
    mesh.export_obj(&path)?;
    let obj = std::fs::read_to_string(&path)?;
    let mut current = "";
    let mut faces = Vec::new();
    for line in obj.lines() {
        if let Some(name) = line.strip_prefix("usemtl ") {
            current = name;
        } else if line.starts_with("f ") {
            faces.push(current);
        }
    }
    assert_eq!(faces, ["part_0", "part_0_1", "part_0"]);
    let mtl = std::fs::read_to_string(path.with_extension("mtl"))?;
    assert_eq!(mtl.matches("newmtl ").count(), 2);
    for (name, red) in [("0", 20), ("0_1", 10)] {
        let png = format!("maps_{name}.png");
        assert!(mtl.contains(&format!("newmtl part_{name}\nKd 1 1 1\nmap_Kd {png}")));
        assert_eq!(image::open(dir.path().join(png))?.into_rgba8(), pixel(red));
    }
    mesh.set_texture(pixel(30));
    mesh.export_obj(&dir.path().join("override.obj"))?;
    assert_eq!(
        image::open(dir.path().join("override_0.png"))?.into_rgba8(),
        pixel(30)
    );
    assert!(!dir.path().join("override_0_1.png").exists());
    Ok(())
}

#[test]
fn failed_obj_publish_removes_only_new_sidecars_and_allows_retry() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mesh = viewport_triangle();
    let path = dir.path().join("retry.obj");
    let png = dir.path().join("retry_0.png");
    let mtl = path.with_extension("mtl");
    std::fs::create_dir(&path)?;
    assert!(mesh.export_obj(&path).is_err());
    assert!(path.is_dir() && !png.exists() && !mtl.exists());
    std::fs::remove_dir(&path)?;
    mesh.export_obj(&path)?;
    assert!(path.is_file() && png.is_file() && mtl.is_file());
    std::fs::remove_file(&mtl)?;
    let original = std::fs::read(&png)?;
    assert!(mesh.export_obj(&path).is_err());
    assert_eq!(std::fs::read(&png)?, original);
    assert!(!mtl.exists());
    Ok(())
}

#[test]
fn outfit_exchange() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("source.obj");
    std::fs::write(
        &input,
        "v -1 0 -1\nv 1 0 -1\nv 0 0 1\nvt 0.25 0.25\nf -3/1 -2/1 -1/1",
    )?;
    let mut mesh = Preview::load(&input, None)?;
    mesh.set_texture(image::RgbaImage::from_pixel(
        1,
        1,
        image::Rgba([255, 0, 0, 255]),
    ));
    let uv = mesh.pick_uv(0., 0., 1., [0.5, 0.5]).unwrap();
    assert!((uv[1] - 0.75).abs() < 0.001);
    let plain = mesh.render(0., 0., 1., 64, 64);
    mesh.wireframe = true;
    assert_ne!(plain, mesh.render(0., 0., 1., 64, 64));
    let mut upper = Preview::load(&input, None)?;
    upper.heel_offset = 2.;
    mesh.append(upper)?;
    let out = dir.path().join("out.obj");
    mesh.export_obj(&out)?;
    let reloaded = Preview::load(&out, Some(&dir.path().join("out_0.png")))?;
    assert_eq!(reloaded.triangles.len(), 2);
    assert_eq!(reloaded.vertices[5][2], 3.);
    let png = dir.path().join("thumb.png");
    mesh.save_png(&png, 0., 0., 1., 64)?;
    assert_eq!(
        image::open(png)?.into_rgba8().into_raw(),
        mesh.render(0., 0., 1., 64, 64)
    );
    Ok(())
}

#[cfg(test)]
#[path = "../../scripts/blender_exchange.rs"]
mod blender_exchange;
