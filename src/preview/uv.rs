use super::*;
use image::{ImageFormat, Rgba, RgbaImage};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MeshStats {
    pub vertices: usize,
    pub triangles: usize,
    pub bounds: Option<[[f32; 3]; 2]>,
    pub uv_bounds: Option<[[f32; 2]; 2]>,
    pub missing_uv_triangles: usize,
    pub degenerate_uv_triangles: usize,
    pub out_of_bounds_uv_triangles: usize,
}

fn expand<const N: usize>(bounds: &mut Option<[[f32; N]; 2]>, point: [f32; N]) {
    let [min, max] = bounds.get_or_insert([point; 2]);
    for (axis, coordinate) in point.into_iter().enumerate() {
        min[axis] = min[axis].min(coordinate);
        max[axis] = max[axis].max(coordinate);
    }
}

impl Preview {
    pub(crate) fn set_zone_texture(&mut self, layer: usize, image: RgbaImage) {
        if layer == 0 {
            self.set_texture(image)
        } else if let Some(child) = self.parts.get_mut(layer - 1) {
            child.set_texture(image)
        }
    }

    fn vertex_uv(&self, index: u32) -> Option<[f32; 2]> {
        let index = index as usize;
        self.has_uv.get(index).copied().unwrap_or(false).then(|| {
            let [_, _, _, u, v] = self.vertices[index];
            [u, v]
        })
    }

    pub fn mesh_stats(&self) -> MeshStats {
        let mut stats = MeshStats {
            vertices: self.vertices.len(),
            triangles: self.triangles.len(),
            ..Default::default()
        };
        for (index, [x, y, z, u, v]) in self.vertices.iter().copied().enumerate() {
            expand(&mut stats.bounds, [x, y, z]);
            if self.has_uv.get(index) == Some(&true) {
                expand(&mut stats.uv_bounds, [u, v]);
            }
        }
        for &triangle in &self.triangles {
            let [Some(a), Some(b), Some(c)] = triangle.map(|index| self.vertex_uv(index)) else {
                stats.missing_uv_triangles += 1;
                continue;
            };
            if [a, b, c]
                .into_iter()
                .flatten()
                .any(|v| !(0. ..=1.).contains(&v))
            {
                stats.out_of_bounds_uv_triangles += 1;
            }
            let [a, b, c] = [a, b, c].map(|p| glam::DVec2::from_array(p.map(f64::from)));
            if (b - a).perp_dot(c - a) == 0. {
                stats.degenerate_uv_triangles += 1;
            }
        }
        stats
    }

    /// Draw the active mesh's UV0 edges over a texture in texture pixel coordinates.
    pub fn uv_overlay(&self, image: &mut RgbaImage) -> Result<()> {
        ensure!(image.width() > 0 && image.height() > 0, "Empty UV image");
        let mut edges = HashSet::new();
        for &[a, b, c] in &self.triangles {
            let [Some(a_uv), Some(b_uv), Some(c_uv)] = [a, b, c].map(|id| self.vertex_uv(id))
            else {
                continue;
            };
            for ((start, end), [p, q]) in [
                ((a, b), [a_uv, b_uv]),
                ((b, c), [b_uv, c_uv]),
                ((c, a), [c_uv, a_uv]),
            ] {
                if edges.insert((start.min(end), start.max(end))) {
                    draw_uv_edge(image, p.map(f64::from), q.map(f64::from));
                }
            }
        }
        ensure!(
            !edges.is_empty(),
            "The active mesh has no complete UV triangles"
        );
        Ok(())
    }

    pub fn save_uv_template(&self, path: &Path, width: u32, height: u32) -> Result<()> {
        ensure!(
            (1..=4096).contains(&width) && (1..=4096).contains(&height),
            "Invalid UV template dimensions"
        );
        let mut image = RgbaImage::new(width, height);
        self.uv_overlay(&mut image)?;
        image.save_with_format(path, ImageFormat::Png)?;
        Ok(())
    }
}

fn draw_uv_edge(image: &mut RgbaImage, start: [f64; 2], end: [f64; 2]) {
    // Clip each edge against the texture tile before rounding to pixels.
    let mut near: f64 = 0.;
    let mut far: f64 = 1.;
    let delta = [end[0] - start[0], end[1] - start[1]];
    for (p, d) in start.into_iter().zip(delta) {
        if d == 0. {
            if !(0. ..=1.).contains(&p) {
                return;
            }
        } else {
            let a = -p / d;
            let b = (1. - p) / d;
            near = near.max(a.min(b));
            far = far.min(a.max(b));
        }
    }
    if near > far {
        return;
    }
    let limits = [f64::from(image.width() - 1), f64::from(image.height() - 1)];
    let pixel = |t: f64| -> [f64; 2] {
        std::array::from_fn(|axis| {
            ((start[axis] + delta[axis] * t).clamp(0., 1.) * limits[axis]).round()
        })
    };
    let a = pixel(near);
    let b = pixel(far);
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let steps = dx.abs().max(dy.abs()) as u32;
    for step in 0..=steps {
        let t = f64::from(step) / f64::from(steps.max(1));
        let x = (a[0] + dx * t).round() as u32;
        let y = (a[1] + dy * t).round() as u32;
        image.put_pixel(x, y, Rgba([40, 235, 255, 255]));
    }
}

#[test]
fn uv_diagnostics_and_template() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("mesh.obj");
    std::fs::write(
        &source,
        concat!(
            "v 0 0 0\nv 2 0 0\nv 0 3 0\n",
            "vt -1 1\nvt 1 1\nvt 0.5 0\n",
            "f 1/1 2/2 3/3\nf 1/1 2/1 3/1\nf 1 2/2 3/3\n",
        ),
    )?;
    let mut mesh = Preview::load(&source, None)?;
    mesh.append(Preview::load(&source, None)?)?;
    assert_eq!(
        mesh.mesh_stats(),
        MeshStats {
            vertices: 9,
            triangles: 3,
            bounds: Some([[0., 0., 0.], [2., 3., 0.]]),
            uv_bounds: Some([[-1., 0.], [1., 1.]]),
            missing_uv_triangles: 1,
            degenerate_uv_triangles: 1,
            out_of_bounds_uv_triangles: 2,
        }
    );
    let template = dir.path().join("template.png");
    mesh.save_uv_template(&template, 9, 5)?;
    let image = image::open(template)?.into_rgba8();
    assert_eq!(image.dimensions(), (9, 5));
    assert_eq!(image.get_pixel(0, 0)[3], 255);
    assert_eq!(image.get_pixel(8, 0)[3], 255);
    assert_eq!(image.get_pixel(4, 4)[3], 255);
    assert_eq!(image.get_pixel(0, 4)[3], 0);
    assert!(Preview::default().uv_overlay(&mut image.clone()).is_err());
    let exchange = dir.path().join("exchange.obj");
    mesh.export_obj(&exchange)?;
    let reopened = Preview::load(&exchange, None)?.mesh_stats();
    assert_eq!(reopened.missing_uv_triangles, 2);
    Ok(())
}

#[test]
#[ignore = "Set VCLOTH_SAMPLE to a folder of owned Legacy garments"]
fn uv_real_garment() -> Result<()> {
    let root = std::path::PathBuf::from(std::env::var("VCLOTH_SAMPLE")?);
    let model = std::fs::read_dir(root)?
        .filter_map(|entry| entry.ok().map(|file| file.path()))
        .find(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().ends_with("jbib_000_u.ydd"))
        })
        .context("Missing jbib_000_u.ydd sample")?;
    let mesh = Preview::load(&model, None)?;
    let stats = mesh.mesh_stats();
    println!("{}: {stats:?}", model.display());
    assert!(stats.vertices > 0 && stats.triangles > 0);
    assert!(stats.uv_bounds.is_some());
    assert_eq!(stats.missing_uv_triangles, 0);
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("uv.png");
    mesh.save_uv_template(&path, 512, 256)?;
    let image = image::open(path)?.into_rgba8();
    assert_eq!(image.dimensions(), (512, 256));
    assert!(image.pixels().any(|pixel| pixel[3] != 0));
    assert!(image.pixels().any(|pixel| pixel[3] == 0));
    Ok(())
}
