use crate::{preview::Preview, tattoo::TattooSpec};
use anyhow::{Result, ensure};
use gpui::RenderImage;
use image::{Rgba, RgbaImage};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use crate::tattoo::TattooZone;
#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ZoneMesh {
    pub female: bool,
    pub zone: TattooZone,
    pub path: String,
}

pub(crate) fn merge_set(mut custom: Vec<ZoneMesh>, defaults: &[ZoneMesh]) -> Vec<ZoneMesh> {
    for file in defaults {
        if !custom
            .iter()
            .any(|m| m.female == file.female && m.zone == file.zone)
        {
            custom.push(file.clone());
        }
    }
    custom
}

pub fn read_set(root: &Path) -> Result<Vec<ZoneMesh>> {
    let mut out = vec![];
    for female in [false, true] {
        let gender = if female { "female" } else { "male" };
        for dir in [root.to_owned(), root.join(gender)] {
            if !dir.is_dir() {
                continue;
            }
            for file in std::fs::read_dir(&dir)? {
                let file = file?;
                if !file.file_type()?.is_file() {
                    continue;
                }
                let path = file.path();
                let ext = path
                    .extension()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_ascii_lowercase();
                if !matches!(ext.as_str(), "obj" | "ydd") {
                    continue;
                }
                let stem = path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_ascii_lowercase();
                let name = if dir == root {
                    let Some(n) = stem.strip_prefix(&format!("{gender}_")) else {
                        continue;
                    };
                    n
                } else {
                    &stem
                };
                if let Some(zone) = TattooZone::ALL.into_iter().find(|z| {
                    z.game_name()[5..]
                        .eq_ignore_ascii_case(name.strip_prefix("zone_").unwrap_or(name))
                }) {
                    out.push(ZoneMesh {
                        female,
                        zone,
                        path: path.to_string_lossy().into_owned(),
                    });
                    ensure!(out.len() <= 12, "Duplicate body zones");
                }
            }
        }
    }
    ensure!(
        !out.is_empty(),
        "Use male/torso.obj, female/left_arm.ydd or gender-prefixed filenames."
    );
    Ok(out)
}

#[derive(Default)]
struct Body {
    mesh: Option<Arc<Preview>>,
    // One upper-body mesh can represent the torso and both arms.
    zones: Vec<Vec<TattooZone>>,
}
pub struct Placement {
    bodies: [Body; 2],
    female: bool,
    artwork: Option<(PathBuf, Arc<RgbaImage>)>,
    textured: Option<Preview>,
    pending: std::sync::Weak<()>,
    redraw: bool,
    repaint: bool,
    pub status: String,
    pub frame: Option<Arc<RenderImage>>,
    pub camera: [f32; 3],
    pub grid: bool,
    pub flat: bool,
}

impl Default for Placement {
    fn default() -> Self {
        Self {
            bodies: Default::default(),
            female: false,
            artwork: None,
            textured: None,
            pending: Default::default(),
            redraw: false,
            repaint: false,
            status: String::new(),
            frame: None,
            camera: [0., 0., 1.],
            grid: true,
            flat: false,
        }
    }
}

impl Placement {
    pub fn load_with_defaults(
        &mut self,
        custom: &[ZoneMesh],
        defaults: Vec<ZoneMesh>,
    ) -> Result<()> {
        self.load_set(&merge_set(custom.to_vec(), &defaults))
    }

    pub fn load_set(&mut self, files: &[ZoneMesh]) -> Result<()> {
        let mut bodies: [Body; 2] = Default::default();
        let mut paths = [Vec::new(), Vec::new()];
        for file in files {
            let body = &mut bodies[file.female as usize];
            ensure!(
                !body.zones.iter().any(|zones| zones.contains(&file.zone)),
                "Duplicate zone for {}",
                file.zone.label()
            );
            let paths = &mut paths[file.female as usize];
            if let Some(layer) = paths.iter().position(|path| *path == file.path.as_str()) {
                body.zones[layer].push(file.zone);
                continue;
            }
            let mesh = Preview::load(Path::new(&file.path), None)?;
            let stats = mesh.mesh_stats();
            ensure!(
                stats.triangles > 0
                    && stats.missing_uv_triangles == 0
                    && stats.triangles > stats.degenerate_uv_triangles,
                "Choose a zone mesh with UV coordinates."
            );
            if let Some(first) = &mut body.mesh {
                Arc::make_mut(first).append(mesh)?
            } else {
                body.mesh = Some(Arc::new(mesh))
            }
            paths.push(file.path.as_str());
            body.zones.push(vec![file.zone]);
        }
        self.bodies = bodies;
        self.invalidate_mesh();
        self.flat = false;
        self.camera = [0., 0., 1.];
        Ok(())
    }
    pub fn is_3d(&self) -> bool {
        self.has_mesh() && !self.flat
    }
    pub fn has_mesh(&self) -> bool {
        self.bodies[self.female as usize].mesh.is_some()
    }
    pub fn rebind(&mut self, paths: &crate::project::ManagedPaths) {
        if let Some((file, _)) = &mut self.artwork
            && let Some(dest) = file.to_str().and_then(|s| paths.get(s))
        {
            *file = dest.into();
        }
    }
    pub fn png(&self) -> Option<&Path> {
        self.artwork.as_ref().map(|a| a.0.as_path())
    }
    pub fn load_png(&mut self, path: &Path) -> Result<()> {
        let (w, h) = image::image_dimensions(path)?;
        ensure!(
            w > 0 && h > 0 && u64::from(w) * u64::from(h) <= 16777216,
            "Choose artwork up to 16 megapixels."
        );
        let art = image::open(path)?.into_rgba8();
        ensure!(
            art.pixels().any(|p| p[3] != 0) && art.pixels().any(|p| p[3] != 255),
            "Use PNG artwork with visible and transparent pixels."
        );
        self.artwork = Some((path.to_owned(), Arc::new(art)));
        Ok(())
    }
    pub fn hit(&self, xy: [f32; 2], zone: TattooZone) -> Option<(TattooZone, [f32; 2])> {
        if !xy.iter().all(|v| (0.0..=1.0).contains(v)) {
            return None;
        }
        if self.is_3d() {
            let [a, b, z] = self.camera;
            let body = &self.bodies[self.female as usize];
            let hit = body.mesh.as_ref()?.pick_mesh(a, b, z, xy)?;
            let uv = hit.uv?;
            let zones = body.zones.get(hit.layer)?;
            let picked = if zones.contains(&zone) {
                zone
            } else {
                zones[0]
            };
            return uv
                .iter()
                .all(|v| (0.0..=1.0).contains(v))
                .then_some((picked, uv));
        }
        Some((zone, xy))
    }
    fn invalidate_mesh(&mut self) {
        self.pending = Default::default();
        self.textured = None;
        self.frame = None;
        self.status.clear();
        self.redraw = false;
    }

    pub fn orbit_changed(&mut self) {
        self.redraw = self.is_3d();
    }

    pub fn draw(&mut self, spec: &TattooSpec) {
        if self.female != spec.female {
            self.invalidate_mesh();
        }
        self.female = spec.female;
        if self.is_3d() {
            self.redraw = true;
            self.repaint = true;
        } else {
            self.invalidate_mesh();
            self.frame = Some(frame(zone_texture(
                self.artwork.as_ref().map(|a| a.1.as_ref()),
                spec,
                self.grid,
                512,
            )));
        }
    }

    pub(crate) fn save_preview(&mut self, spec: &TattooSpec, path: &Path) -> Result<()> {
        if self.flat {
            zone_texture(
                self.artwork.as_ref().map(|a| a.1.as_ref()),
                spec,
                self.grid,
                512,
            )
            .save(path)?;
            return Ok(());
        }
        self.draw(spec);
        let Some(mut draw) = self.request(spec) else {
            anyhow::bail!("No mesh for this body");
        };
        draw.paint_mesh().save_viewport_png(
            path,
            crate::preview::ViewportCamera::new(self.camera, [0.; 2]),
            [512, 512],
            false,
        )
    }

    fn request(&mut self, spec: &TattooSpec) -> Option<Draw> {
        if !self.redraw || !self.is_3d() || self.pending.strong_count() != 0 {
            return None;
        }
        let body = &self.bodies[self.female as usize];
        let ticket = Arc::new(());
        self.pending = Arc::downgrade(&ticket);
        self.redraw = false;
        let paint = std::mem::take(&mut self.repaint) || self.textured.is_none();
        Some(Draw {
            ticket,
            base: body.mesh.clone()?,
            mesh: self.textured.take(),
            camera: self.camera,
            paint: paint.then(|| {
                (
                    body.zones
                        .iter()
                        .map(|zones| zones.contains(&spec.zone))
                        .collect(),
                    self.artwork.as_ref().map(|a| a.1.clone()),
                    spec.clone(),
                    self.grid,
                )
            }),
        })
    }

    fn present(
        &mut self,
        ticket: &Arc<()>,
        mesh: Preview,
        image: Arc<RenderImage>,
        status: String,
    ) -> bool {
        if !self.pending.ptr_eq(&Arc::downgrade(ticket)) {
            return false;
        }
        self.pending = Default::default();
        self.textured = Some(mesh);
        self.frame = Some(image);
        self.status = status;
        true
    }
}

type TattooPaint = (Vec<bool>, Option<Arc<RgbaImage>>, TattooSpec, bool);

struct Draw {
    ticket: Arc<()>,
    base: Arc<Preview>,
    mesh: Option<Preview>,
    camera: [f32; 3],
    paint: Option<TattooPaint>,
}

impl Draw {
    fn paint_mesh(&mut self) -> Preview {
        let mut mesh = self.mesh.take().unwrap_or_else(|| (*self.base).clone());
        if let Some((paint_layers, art, spec, grid)) = self.paint.take() {
            for (idx, selected) in paint_layers.into_iter().enumerate() {
                mesh.set_zone_texture(
                    idx,
                    if selected {
                        // A partial mesh set may have no layer for this zone.
                        zone_texture(art.as_deref(), &spec, grid, 512)
                    } else {
                        RgbaImage::from_pixel(1, 1, Rgba([183, 158, 143, 255]))
                    },
                );
            }
        }
        mesh
    }

    fn render(
        mut self,
        renderer: &mut crate::DesktopRenderer,
    ) -> (Arc<()>, Preview, Arc<RenderImage>) {
        let mesh = self.paint_mesh();
        let camera = crate::preview::ViewportCamera::new(self.camera, [0.; 2]);
        let pixels = renderer.render(&mesh, camera, [512, 512]);
        (
            self.ticket,
            mesh,
            frame(RgbaImage::from_raw(512, 512, pixels).expect("square frame")),
        )
    }
}

fn frame(mut pixels: RgbaImage) -> Arc<RenderImage> {
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]))
}

impl crate::Studio {
    pub(super) fn submit_placement(&mut self, cx: &mut gpui::Context<Self>) {
        use gpui::AppContext;
        let Some(draw) = self.tools.placement.request(&self.tools.tattoo) else {
            return;
        };
        let mut renderer = self.renderer.clone();
        let task = cx.background_spawn(async move {
            let result = draw.render(&mut renderer);
            (renderer, result)
        });
        cx.spawn(async move |this, cx| {
            let (renderer, (ticket, mesh, image)) = task.await;
            let _ = this.update(cx, |s, cx| {
                if s.tools
                    .placement
                    .present(&ticket, mesh, image, renderer.status)
                {
                    s.renderer.failure = renderer.failure;
                    if s.tools.tattoo_open {
                        s.submit_placement(cx);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }
}

fn zone_texture(art: Option<&RgbaImage>, spec: &TattooSpec, grid: bool, size: u32) -> RgbaImage {
    let mut map = RgbaImage::from_pixel(size, size, Rgba([183, 158, 143, 255]));
    if grid {
        for n in 0..=10 {
            let line = (n * size / 10).min(size - 1);
            let ink = if n == 5 {
                Rgba([90, 61, 66, 255])
            } else {
                Rgba([132, 110, 103, 255])
            };
            for k in 0..size {
                map.put_pixel(k, line, ink);
                map.put_pixel(line, k, ink)
            }
        }
    }
    let Some(art) = art else { return map };
    let (sin, cos) = spec.rotation.to_radians().sin_cos();
    let [cx, cy] = spec.position.map(|v| v * size as f32);
    let [w, h] = spec.scale.map(|v| v * size as f32);
    let rx = (cos.abs() * w + sin.abs() * h) * 0.5;
    let ry = (sin.abs() * w + cos.abs() * h) * 0.5;
    for y in (cy - ry) as u32..((cy + ry).ceil() as u32).min(size) {
        for x in (cx - rx) as u32..((cx + rx).ceil() as u32).min(size) {
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            let u = (dx * cos + dy * sin) / w + 0.5;
            let v = (dy * cos - dx * sin) / h + 0.5;
            if !(0.0..1.).contains(&u) || !(0.0..1.).contains(&v) {
                continue;
            }
            let src = art.get_pixel(
                ((u * art.width() as f32) as u32).min(art.width() - 1),
                ((v * art.height() as f32) as u32).min(art.height() - 1),
            );
            if src[3] == 0 {
                continue;
            }
            let dest = map.get_pixel_mut(x, y);
            if src[3] == 255 {
                *dest = *src;
                continue;
            }
            let alpha = u32::from(src[3]);
            for c in 0..3 {
                dest[c] = ((u32::from(src[c]) * alpha + u32::from(dest[c]) * (255 - alpha) + 127)
                    / 255) as u8;
            }
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    fn triangle(path: &Path, x: i32) -> Result<()> {
        std::fs::write(
            path,
            format!(
                "v {} 0 -1\nv {} 0 -1\nv {x} 0 1\nvt 0 0\nvt 1 0\nvt 0.5 1\nf 1/1 2/2 3/3\n",
                x - 1,
                x + 1
            ),
        )?;
        Ok(())
    }

    #[test]
    fn shared_body_mesh_uses_selected_zone_for_hits_and_paint() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let model = dir.path().join("body.obj");
        triangle(&model, 0)?;
        let mut view = Placement::default();
        for zones in [
            &[TattooZone::Torso, TattooZone::LeftArm, TattooZone::RightArm][..],
            &[TattooZone::LeftLeg, TattooZone::RightLeg],
        ] {
            let files = zones
                .iter()
                .map(|&zone| ZoneMesh {
                    female: false,
                    zone,
                    path: model.to_string_lossy().into_owned(),
                })
                .collect::<Vec<_>>();
            view.load_set(&files)?;
            for &zone in zones {
                let spec = TattooSpec {
                    female: false,
                    zone,
                    ..Default::default()
                };
                view.draw(&spec);
                assert_eq!(view.hit([0.5, 0.5], zone).unwrap().0, zone);
                let draw = view.request(&spec).unwrap();
                assert_eq!(draw.paint.unwrap().0, [true]);
            }
        }
        Ok(())
    }

    #[test]
    fn changing_one_zone_preserves_defaults_and_clearing_restores_it() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let zone = |name: &str, x: i32, zone| -> Result<ZoneMesh> {
            let path = dir.path().join(name);
            triangle(&path, x)?;
            Ok(ZoneMesh {
                female: false,
                zone,
                path: path.to_string_lossy().into_owned(),
            })
        };
        let default = zone("upper.obj", -1, TattooZone::Torso)?;
        let defaults = vec![
            default.clone(),
            ZoneMesh {
                zone: TattooZone::LeftArm,
                ..default
            },
        ];
        let custom = zone("arm.obj", 1, TattooZone::LeftArm)?;
        let mut view = Placement::default();
        view.load_with_defaults(&[custom], defaults.clone())?;
        let pick = |view: &Placement, x| view.hit([x, 0.5], TattooZone::LeftArm).unwrap().0;
        assert_eq!(pick(&view, 0.3), TattooZone::Torso);
        assert_eq!(pick(&view, 0.7), TattooZone::LeftArm);
        view.load_with_defaults(&[], defaults)?;
        assert_eq!(pick(&view, 0.5), TattooZone::LeftArm);
        assert_eq!(
            view.hit([0.5, 0.5], TattooZone::Torso).unwrap().0,
            TattooZone::Torso
        );
        Ok(())
    }

    #[test]
    fn zone_set_picks_visible_side_and_survives_archive() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let left = root.join("male_left_arm.obj");
        let right = root.join("male_right_arm.obj");
        triangle(&left, -1)?;
        triangle(&right, 1)?;
        let project = crate::project::Project {
            zone_meshes: read_set(root)?,
            ..Default::default()
        };
        let zip = root.join("test.zip");
        crate::package::export_project(&zip, &project, None)?;
        std::fs::remove_file(left)?;
        std::fs::remove_file(right)?;
        let path = crate::package::import_project(&zip, &root.join("unpacked"))?;
        let project = crate::project::open(&path)?;
        let mut view = Placement::default();
        view.load_set(&project.zone_meshes)?;
        let mut spec = TattooSpec {
            female: false,
            ..Default::default()
        };
        view.draw(&spec);
        let hits = (0..100)
            .filter_map(|x| view.hit([x as f32 / 100., 0.5], spec.zone).map(|h| h.0))
            .collect::<Vec<_>>();
        assert_eq!(hits.first(), Some(&TattooZone::LeftArm));
        assert_eq!(hits.last(), Some(&TattooZone::RightArm));
        assert!(
            view.load_set(&[
                project.zone_meshes[0].clone(),
                project.zone_meshes[0].clone()
            ])
            .is_err()
        );
        assert!(view.is_3d());
        spec.female = true;
        view.draw(&spec);
        assert!(!view.is_3d());
        Ok(())
    }
    #[test]
    fn zone_rotation_and_visible_mesh_hits() -> Result<()> {
        let ink = RgbaImage::from_fn(2, 1, |x, _| {
            Rgba([10, 20, 30, if x == 0 { 255 } else { 0 }])
        });
        let mut spec = TattooSpec {
            scale: [0.6, 0.2],
            ..Default::default()
        };
        let flat = zone_texture(Some(&ink), &spec, false, 100);
        assert_eq!(flat.get_pixel(30, 50).0, [10, 20, 30, 255]);
        assert_eq!(flat.get_pixel(70, 50).0, [183, 158, 143, 255]);
        spec.rotation = 90.;
        let rotated = zone_texture(Some(&ink), &spec, false, 100);
        assert_eq!(rotated.get_pixel(50, 30).0, [10, 20, 30, 255]);
        assert_ne!(rotated.get_pixel(30, 50), flat.get_pixel(30, 50));
        let dir = tempfile::tempdir()?;
        let model = dir.path().join("zone.obj");
        triangle(&model, 0)?;
        let png = dir.path().join("ink.png");
        ink.save(&png)?;
        let mut view = Placement::default();
        view.load_png(&png)?;
        let files = vec![ZoneMesh {
            female: spec.female,
            zone: spec.zone,
            path: model.to_string_lossy().into_owned(),
        }];
        view.load_set(&files)?;
        view.draw(&spec);
        let draw = view.request(&spec).unwrap();
        view.camera[0] = 0.25;
        view.orbit_changed();
        assert!(view.request(&spec).is_none());
        let (ticket, mesh, image) = draw.render(&mut Default::default());
        assert!(view.present(&ticket, mesh, image, String::new()));
        assert!(view.frame.is_some());
        let next = view.request(&spec).unwrap();
        assert!(next.paint.is_none() && next.mesh.is_some());
        assert_eq!(next.camera[0], 0.25);
        view.camera[0] = 0.;
        assert!(view.hit([0.01, 0.01], spec.zone).is_none());
        let hit = view.hit([0.5, 0.5], spec.zone).unwrap().1;
        assert!(hit.iter().all(|v| (v - 0.5).abs() < 0.02));
        view.flat = true;
        view.draw(&spec);
        let (ticket, mesh, image) = next.render(&mut Default::default());
        assert!(!view.present(&ticket, mesh, image, String::new()));
        assert_eq!(
            view.hit([0.2, 0.8], spec.zone),
            Some((spec.zone, [0.2, 0.8]))
        );
        Ok(())
    }
}
