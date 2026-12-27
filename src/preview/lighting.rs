use anyhow::{Context, Result, ensure};
use glam::{Mat3, Vec3};
use image::{ImageFormat, ImageReader, Limits, Rgb32FImage};
use std::{
    f32::consts::{PI, TAU},
    path::Path,
    sync::Arc,
};

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum LightingPreset {
    #[default]
    Studio,
    Soft,
    Contrast,
    Rim,
    Overcast,
    Neutral,
    Game,
    Hour(u8),
}

impl LightingPreset {
    pub const ALL: [Self; 7] = [
        Self::Studio,
        Self::Soft,
        Self::Contrast,
        Self::Rim,
        Self::Overcast,
        Self::Neutral,
        Self::Game,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Studio => "Studio",
            Self::Soft => "Soft",
            Self::Contrast => "Contrast",
            Self::Rim => "Rim",
            Self::Overcast => "Overcast",
            Self::Neutral => "Neutral",
            Self::Game => "Game preview",
            Self::Hour(12) => "Daylight",
            Self::Hour(6..=7 | 17..=18) => "Golden hour",
            Self::Hour(8..=16) => "Sun",
            Self::Hour(_) => "Night",
        }
    }

    pub fn description(self) -> String {
        match self {
            Self::Hour(h) => format!("{} · {h:02}:00", self.label()),
            _ => self.label().to_owned(),
        }
    }

    // A preview day with sunrise at 06:00. Keep the light fixed relative
    // to the camera so turning the garment exposes different surfaces.
    fn daylight(hour: u8) -> f32 {
        (((f32::from(hour) - 6.) * TAU / 24.).sin() * 3. + 0.5).clamp(0., 1.)
    }

    pub(super) fn color(self) -> Vec3 {
        let Self::Hour(hour) = self else {
            return Vec3::ONE;
        };
        let day = Self::daylight(hour);
        let height = ((f32::from(hour) - 6.) * TAU / 24.).sin().max(0.);
        let sun = Vec3::new(1., 0.72, 0.48).lerp(Vec3::ONE, (height * 1.5).min(1.));
        Vec3::new(0.60, 0.76, 1.).lerp(sun, day)
    }

    // Character layers use the same generic shader as clothing. Their authoring
    // values can produce blown-out highlights under the studio key. Limit only
    // the preview response, retaining authored values in game preview.
    pub(super) fn surface_shine(self, [amount, power]: [f32; 2], skin: bool) -> [f32; 2] {
        if self == Self::Game {
            return [amount, power];
        }
        let amount = if skin {
            (amount * 0.28).min(0.22)
        } else {
            amount
        };
        let gain = match self {
            Self::Overcast => 0.45,
            Self::Neutral => 0.12,
            _ => 1.,
        };
        [amount * gain, power]
    }

    fn key(self) -> (Vec3, f32, f32) {
        let (direction, ambient, diffuse) = match self {
            Self::Hour(hour) => {
                let (height, east) = ((f32::from(hour) - 6.) * TAU / 24.).sin_cos();
                let day = Self::daylight(hour);
                let direction = Vec3::new(-east, -0.40, height.abs());
                (direction, 0.20 + 0.22 * day, 0.37 + 0.39 * day)
            }
            Self::Studio => (Vec3::new(-0.35, -0.78, 0.52), 0.48, 0.58),
            Self::Soft => (Vec3::new(0.25, -0.94, 0.35), 0.68, 0.30),
            Self::Contrast => (Vec3::new(-0.62, -0.43, 0.65), 0.22, 0.91),
            Self::Rim => (Vec3::new(0.83, 0.27, 0.48), 0.36, 0.84),
            Self::Overcast => (Vec3::new(-0.14, -0.45, 0.88), 0.72, 0.26),
            Self::Neutral => (-Vec3::Y, 0.85, 0.15),
            Self::Game => (Vec3::new(-0.42, -0.54, 0.73), 0.43, 0.81),
        };
        (direction.normalize(), ambient, diffuse)
    }
}

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum SkinHighlights {
    #[default]
    Soft,
    Matte,
    Original,
}

#[derive(Clone, Default)]
pub struct Lighting {
    pub skin_highlights: SkinHighlights,
    pub preset: LightingPreset,
    pub panorama: Option<Arc<HdrPanorama>>,
}

pub struct HdrPanorama {
    pixels: Vec<Vec3>,
    width: usize,
    height: usize,
    diffuse: [Vec3; 9],
    reflections: Vec<Vec3>,
    packed: std::sync::OnceLock<super::gpu_frame::Image>,
}

// Presets carry only the bounded, linear RGB samples used by the renderer.
// Recompute the lighting coefficients instead of trusting serialized values.
#[derive(serde::Serialize, serde::Deserialize)]
struct StoredLighting {
    #[serde(default)]
    skin_highlights: SkinHighlights,
    preset: LightingPreset,
    panorama: Option<(u32, Vec<[f32; 3]>)>,
}

impl serde::Serialize for Lighting {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        StoredLighting {
            preset: self.preset,
            skin_highlights: self.skin_highlights,
            panorama: self.panorama.as_ref().map(|p| {
                (
                    p.width as u32,
                    p.pixels.iter().map(|v| v.to_array()).collect(),
                )
            }),
        }
        .serialize(serializer)
    }
}
impl<'de> serde::Deserialize<'de> for Lighting {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let saved = StoredLighting::deserialize(deserializer)?;
        if matches!(saved.preset,LightingPreset::Hour(h) if h>=24) {
            return Err(D::Error::custom("Invalid lighting hour"));
        }
        let panorama = if let Some((width, pixels)) = saved.panorama {
            if !(2..=256).contains(&width)
                || width % 2 != 0
                || pixels.len() != (width * width / 2) as usize
            {
                return Err(D::Error::custom("Invalid outfit panorama dimensions"));
            }
            let image = Rgb32FImage::from_raw(width, width / 2, pixels.into_flattened())
                .ok_or_else(|| D::Error::custom("Invalid outfit panorama"))?;
            Some(Arc::new(
                HdrPanorama::from_image(&image).map_err(D::Error::custom)?,
            ))
        } else {
            None
        };
        Ok(Self {
            preset: saved.preset,
            skin_highlights: saved.skin_highlights,
            panorama,
        })
    }
}

#[test]
fn portable_lighting_restores_radiance_and_rejects_invalid_settings() -> Result<()> {
    let image = Rgb32FImage::from_fn(512, 256, |x, y| {
        image::Rgb([x as f32 / 37., y as f32 / 11., 0.2])
    });
    let original = Lighting {
        skin_highlights: SkinHighlights::Matte,
        preset: LightingPreset::Rim,
        panorama: Some(Arc::new(HdrPanorama::from_image(&image)?)),
    };
    let encoded = serde_json::to_vec(&original)?;
    let loaded: Lighting = serde_json::from_slice(&encoded)?;
    let recovered = loaded.panorama.unwrap();
    let before = original.panorama.unwrap();
    assert_eq!(before.pixels, recovered.pixels);
    assert_eq!(before.diffuse, recovered.diffuse);
    let first = before.gpu_image();
    assert!(Arc::ptr_eq(&first.rgba, &before.gpu_image().rgba));
    assert_eq!(first.rgba, recovered.gpu_image().rgba);
    assert_eq!(loaded.skin_highlights, SkinHighlights::Matte);
    let legacy: Lighting = serde_json::from_str(r#"{"preset":"Studio","panorama":null}"#)?;
    assert_eq!(legacy.skin_highlights, SkinHighlights::Soft);
    assert_eq!(loaded.preset, LightingPreset::Rim);
    for invalid in [
        r#"{"preset":{"Hour":24}}"#,
        r#"{"preset":"Studio","panorama":[256,[]]}"#,
        r#"{"preset":"Soft","panorama":[4294967295,[]]}"#,
    ] {
        assert!(serde_json::from_str::<Lighting>(invalid).is_err());
    }
    Ok(())
}

impl HdrPanorama {
    pub(super) fn dimensions(&self) -> [f32; 2] {
        [self.width as f32, self.height as f32]
    }

    // The worker transports RGBA8 images. Each texel carries the four bytes of
    // one float, preserving signed SH coefficients and radiance above 1.0.
    pub(super) fn gpu_image(&self) -> super::gpu_frame::Image {
        self.packed.get_or_init(|| self.pack_image()).clone()
    }

    fn pack_image(&self) -> super::gpu_frame::Image {
        let stride = self.width.max(9) * 3;
        let filtered = self.reflections.chunks_exact(self.width.min(64));
        let height = 1 + self.height + filtered.len();
        let mut rgba = vec![0; stride * 4 * height];
        let rows = std::iter::once(self.diffuse.as_slice())
            .chain(self.pixels.chunks_exact(self.width))
            .chain(filtered);
        for (row, values) in rgba.chunks_exact_mut(stride * 4).zip(rows) {
            for (dst, value) in row.as_chunks_mut::<12>().0.iter_mut().zip(values) {
                for (channel, component) in
                    dst.as_chunks_mut::<4>().0.iter_mut().zip(value.to_array())
                {
                    channel.copy_from_slice(&component.to_le_bytes());
                }
            }
        }
        super::gpu_frame::Image {
            width: stride as u32,
            height: height as u32,
            levels: Vec::new(),
            rgba: rgba.into(),
        }
    }
    pub fn open(path: &Path) -> Result<Self> {
        let mut reader = ImageReader::open(path)?.with_guessed_format()?;
        ensure!(
            matches!(
                reader.format(),
                Some(ImageFormat::Hdr | ImageFormat::OpenExr)
            ),
            "Choose an HDR or OpenEXR panorama"
        );
        let mut limits = Limits::default();
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(4096);
        limits.max_alloc = Some(512 << 20);
        reader.limits(limits);
        let image = reader
            .decode()
            .context("Decoding HDR panorama")?
            .into_rgb32f();
        Self::from_image(&image)
    }

    fn from_image(image: &Rgb32FImage) -> Result<Self> {
        let (w, h) = (image.width() as usize, image.height() as usize);
        ensure!(
            w > 0 && h > 0 && w == 2 * h,
            "Choose a 2:1 equirectangular HDR panorama."
        );
        let width = w.min(256);
        let height = h.min(128);
        let mut pixels = Vec::with_capacity(width * height);
        for y in 0..height {
            for x in 0..width {
                let mut sum = Vec3::ZERO;
                for sy in y * h / height..(y + 1) * h / height {
                    for sx in x * w / width..(x + 1) * w / width {
                        let rgb = Vec3::from_array(image[(sx as u32, sy as u32)].0);
                        ensure!(rgb.is_finite(), "HDR panorama contains non-finite RGB");
                        sum += rgb.clamp(Vec3::ZERO, Vec3::splat(65536.));
                    }
                }
                let count =
                    ((x + 1) * w / width - x * w / width) * ((y + 1) * h / height - y * h / height);
                pixels.push(sum / count as f32);
            }
        }
        let mut panorama = Self {
            reflections: Self::filter_reflections(&pixels, width),
            pixels,
            width,
            height,
            diffuse: [Vec3::ZERO; 9],
            packed: Default::default(),
        };
        // Integrate the constant sky exactly. Sampling the full signal at cell
        // centres otherwise leaks ambient light into directional coefficients.
        let mean = (panorama
            .pixels
            .iter()
            .map(|v| v.as_dvec3())
            .sum::<glam::DVec3>()
            / panorama.pixels.len() as f64)
            .as_vec3();
        panorama.diffuse[0] = mean / 0.282095;
        let width = width.max(32);
        let height = height.max(16);
        let longitude_step = TAU / width as f32;
        for y in 0..height {
            let top = PI * y as f32 / height as f32;
            let bottom = PI * (y + 1) as f32 / height as f32;
            let latitude = (top + bottom) * 0.5;
            let area = longitude_step * (top.cos() - bottom.cos());
            for x in 0..width {
                let azimuth = (x as f32 + 0.5) * longitude_step - PI;
                let direction = Vec3::new(
                    latitude.sin() * azimuth.cos(),
                    latitude.sin() * azimuth.sin(),
                    latitude.cos(),
                );
                let rgb = panorama.sample(direction) - mean;
                for (coefficient, basis) in panorama.diffuse.iter_mut().zip(harmonics(direction)) {
                    *coefficient += rgb * (basis * area);
                }
            }
        }
        // Cosine convolution for Lambertian irradiance divided by pi.
        for (coefficient, multiplier) in panorama.diffuse.iter_mut().zip([
            1.,
            2. / 3.,
            2. / 3.,
            2. / 3.,
            0.25,
            0.25,
            0.25,
            0.25,
            0.25,
        ]) {
            *coefficient *= multiplier;
        }
        Ok(panorama)
    }

    fn irradiance(&self, direction: Vec3) -> Vec3 {
        self.diffuse
            .iter()
            .zip(harmonics(direction))
            .map(|(&coefficient, basis)| coefficient * basis)
            .sum::<Vec3>()
            .max(Vec3::ZERO)
    }

    // Project every source texel into a bounded angular grid, including tiny
    // bright lights. Equal latitude steps cover less solid angle near the poles.
    fn filter_reflections(pixels: &[Vec3], width: usize) -> Vec<Vec3> {
        let w = width.min(64);
        let h = w / 2;
        let count = w * h;
        let mut lights = vec![glam::Vec4::ZERO; count];
        for (i, &rgb) in pixels.iter().enumerate() {
            let x = (2 * (i % width) + 1) * w / (2 * width);
            let y = (2 * (i / width) + 1) * h / width;
            let area = (PI * (2 * (i / width) + 1) as f32 / width as f32).sin();
            lights[y * w + x] += rgb.extend(1.) * area;
        }
        let directions: Vec<_> = (0..count)
            .map(|i| {
                let theta = PI * ((i / w) as f32 + 0.5) / h as f32;
                let phi = TAU * ((i % w) as f32 + 0.5) / w as f32;
                Vec3::new(
                    theta.sin() * phi.cos(),
                    theta.sin() * phi.sin(),
                    theta.cos(),
                )
            })
            .collect();
        let mut levels = vec![Vec3::ZERO; 3 * count];
        for (i, &axis) in directions.iter().enumerate() {
            let mut sums = [glam::Vec4::ZERO; 3];
            for (&dir, &light) in directions.iter().zip(&lights) {
                let cosine = axis.dot(dir);
                if cosine > 0. {
                    let mut weight = cosine * cosine;
                    weight *= weight;
                    for sum in &mut sums {
                        *sum += light * weight;
                        weight *= weight;
                        weight *= weight;
                    }
                }
            }
            for (level, sum) in sums.into_iter().enumerate() {
                levels[level * count + i] = sum.truncate() / sum.w;
            }
        }
        levels
    }

    fn reflection(&self, direction: Vec3, falloff: f32) -> Vec3 {
        // Cosine powers 4, 16 and 64, then the original panorama at 256.
        let lod = (falloff.log2() * 0.5 - 1.).clamp(0., 3.);
        let w = self.width.min(64);
        let uv = Self::uv(direction);
        let sample = |level: usize| {
            if level == 3 {
                Self::bilinear(&self.pixels, self.width, uv)
            } else {
                Self::bilinear(&self.reflections[level * w * w / 2..], w, uv)
            }
        };
        let lo = lod as usize;
        let a = sample(lo);
        if lod.fract() == 0. {
            a
        } else {
            a.lerp(sample(lo + 1), lod.fract())
        }
    }

    fn sample(&self, direction: Vec3) -> Vec3 {
        Self::bilinear(&self.pixels, self.width, Self::uv(direction))
    }

    fn uv(direction: Vec3) -> [f32; 2] {
        [
            direction.y.atan2(direction.x) / TAU + 0.5,
            direction.z.clamp(-1., 1.).acos() / PI,
        ]
    }

    fn bilinear(pixels: &[Vec3], width: usize, [u, v]: [f32; 2]) -> Vec3 {
        let height = width / 2;
        let x = u * width as f32 - 0.5;
        let y = (v * height as f32 - 0.5).clamp(0., (height - 1) as f32);
        let x0 = (x.floor() as isize).rem_euclid(width as isize) as usize;
        let x1 = (x0 + 1) % width;
        let y0 = y.floor() as usize;
        let y1 = (y0 + 1).min(height - 1);
        let tx = x - x.floor();
        pixels[y0 * width + x0]
            .lerp(pixels[y0 * width + x1], tx)
            .lerp(
                pixels[y1 * width + x0].lerp(pixels[y1 * width + x1], tx),
                y.fract(),
            )
    }
}

fn harmonics(Vec3 { x, y, z }: Vec3) -> [f32; 9] {
    [
        0.282095,
        0.488603 * y,
        0.488603 * z,
        0.488603 * x,
        1.092548 * x * y,
        1.092548 * y * z,
        0.315392 * (3. * z * z - 1.),
        1.092548 * x * z,
        0.546274 * (x * x - y * y),
    ]
}

#[derive(Clone, Copy)]
pub(super) struct LightSample {
    pub diffuse: Vec3,
    pub highlight: Vec3,
}

pub(super) struct SceneLighting<'a> {
    pub(super) panorama: Option<&'a HdrPanorama>,
    pub(super) world_from_view: Mat3,
    pub(super) key: Vec3,
    halfway: Vec3,
    pub(super) ambient: f32,
    pub(super) diffuse: f32,
}

impl<'a> SceneLighting<'a> {
    pub fn new(lighting: &'a Lighting, view_from_world: Mat3) -> Self {
        let (key, ambient, diffuse) = lighting.preset.key();
        Self {
            panorama: lighting.panorama.as_deref(),
            world_from_view: view_from_world.transpose(),
            key,
            halfway: (key - Vec3::Y).normalize(),
            ambient,
            diffuse,
        }
    }

    pub fn shade(&self, normal: Vec3, shine: Option<[f32; 2]>) -> LightSample {
        if let Some(panorama) = self.panorama {
            let world_normal = self.world_from_view * normal;
            let irradiance = panorama.irradiance(world_normal);
            let highlight = shine.map_or(Vec3::ZERO, |[amount, falloff]| {
                let reflected =
                    self.world_from_view * (normal * (2. * normal.dot(-Vec3::Y)) + Vec3::Y);
                let gloss = falloff.max(1.) / (falloff.max(1.) + 24.);
                let reflected_light =
                    irradiance.lerp(panorama.reflection(reflected, falloff.max(1.)), gloss);
                Vec3::splat(255. * amount.max(0.)) * compress(reflected_light)
            });
            LightSample {
                diffuse: Vec3::from_array(compress(irradiance).to_array().map(f32::sqrt)),
                highlight,
            }
        } else {
            let facing = normal.dot(self.key).max(0.);
            let highlight = shine.map_or(0., |[amount, falloff]| {
                // Fade at grazing incidence so a broad lobe cannot shine
                // through the unlit side of the garment.
                let visibility = (facing * 8.).min(1.);
                255. * amount
                    * visibility
                    * normal.dot(self.halfway).clamp(0., 1.).powf(falloff.max(1.))
            });
            LightSample {
                diffuse: Vec3::splat(self.ambient + self.diffuse * facing),
                highlight: Vec3::splat(highlight),
            }
        }
    }
}

fn compress(radiance: Vec3) -> Vec3 {
    let luminance = radiance.dot(Vec3::new(0.2126, 0.7152, 0.0722));
    radiance / (1. + luminance * 0.5)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn uniform_sky_has_no_directional_bias() -> Result<()> {
        let colour = Vec3::new(1.5625, 0.46875, 0.15625);
        let image = Rgb32FImage::from_pixel(4, 2, Rgb(colour.to_array()));
        let sky = HdrPanorama::from_image(&image)?;
        for dir in [Vec3::X, Vec3::Y, -Vec3::Z, Vec3::ONE.normalize()] {
            assert!(sky.irradiance(dir).abs_diff_eq(colour, 1e-6));
        }
        Ok(())
    }

    #[test]
    fn rough_reflections_spread_small_lights_across_the_panorama_seam() -> Result<()> {
        let image = Rgb32FImage::from_fn(130, 65, |x, y| {
            Rgb([if x == 0 && y == 32 { 100. } else { 0. }, 0.4, 1.])
        });
        let panorama = HdrPanorama::from_image(&image)?;
        let centre = Vec3::new(-(PI / 130.).cos(), -(PI / 130.).sin(), 0.);
        let sharp = panorama.reflection(centre, 256.);
        let smooth = panorama.reflection(centre, 64.);
        let rough = panorama.reflection(centre, 4.);
        assert!(sharp.x > 99. && sharp.x > smooth.x && smooth.x > rough.x && rough.x > 0.);
        let across = Vec3::new(-1., 0.45, 0.).normalize();
        assert_eq!(panorama.reflection(across, 256.).x, 0.);
        assert!(panorama.reflection(across, 4.).x > panorama.reflection(across, 64.).x);
        for power in [1., 4., 8., 16., 40., 64., 128., 256., 512.] {
            let left = panorama.reflection(Vec3::new(-1., -0.000001, 0.), power);
            let right = panorama.reflection(Vec3::new(-1., 0.000001, 0.), power);
            assert!(left.abs_diff_eq(right, 0.01));
            for dir in [centre, across, Vec3::Z, -Vec3::Z] {
                let rgb = panorama.reflection(dir, power);
                assert!((rgb.y - 0.4).abs() < 0.00001 && (rgb.z - 1.).abs() < 0.00001);
            }
        }
        Ok(())
    }

    #[test]
    fn skin_highlights_are_bounded_without_changing_garment_materials() {
        let authored = [1.4, 64.];
        let studio = LightingPreset::Studio;
        assert_eq!(studio.surface_shine(authored, true), [0.22, 64.]);
        assert_eq!(studio.surface_shine(authored, false), authored);
        assert_eq!(LightingPreset::Game.surface_shine(authored, true), authored);
        assert!(LightingPreset::Neutral.surface_shine(authored, false)[0] < 0.2);
        for preset in LightingPreset::ALL {
            let encoded = serde_json::to_string(&preset).unwrap();
            assert_eq!(
                serde_json::from_str::<LightingPreset>(&encoded).unwrap(),
                preset
            );
        }
    }

    #[test]
    fn day_cycle_changes_direction_color_and_brightness() {
        let at = LightingPreset::Hour;
        assert!(at(7).key().0.x < 0. && at(17).key().0.x > 0.);
        assert!(at(17).color().x > at(17).color().z);
        assert!(at(0).color().z > at(0).color().x);
        assert_eq!(at(12).color(), Vec3::ONE);
        assert!(at(0).key().1 < at(12).key().1);
        for hour in 0..24 {
            assert!(at(hour).key().0.is_normalized());
            assert!(at(hour).color().is_finite());
        }
    }

    #[test]
    fn rear_key_cannot_shine_through_clothing() {
        let settings = Lighting {
            skin_highlights: SkinHighlights::default(),
            preset: LightingPreset::Rim,
            panorama: None,
        };
        let scene = SceneLighting::new(&settings, Mat3::IDENTITY);
        assert!(scene.key.dot(-Vec3::Y) < 0.);
        assert_eq!(scene.shade(-Vec3::Y, Some([1., 1.])).highlight, Vec3::ZERO);
    }

    #[test]
    fn studio_preset_keeps_the_previous_lighting_formula() {
        let settings = Lighting::default();
        let light = Vec3::new(-0.35, -0.78, 0.52).normalize();
        let halfway = (light - Vec3::Y).normalize();
        for normal in [
            -Vec3::Y,
            Vec3::Y,
            Vec3::X,
            Vec3::new(-0.4, -0.7, 0.2).normalize(),
        ] {
            let selected =
                SceneLighting::new(&settings, Mat3::IDENTITY).shade(normal, Some([0.8, 13.]));
            assert_eq!(selected.diffuse.x, 0.48 + 0.58 * normal.dot(light).max(0.));
            assert_eq!(
                selected.highlight.x,
                255. * 0.8 * normal.dot(halfway).clamp(0., 1.).powf(13.)
            );
        }
        let samples = LightingPreset::ALL.map(|preset| {
            let settings = Lighting {
            skin_highlights: SkinHighlights::default(),
                preset,
                panorama: None,
            };
            SceneLighting::new(&settings, Mat3::IDENTITY)
                .shade(-Vec3::Y, None)
                .diffuse
                .x
        });
        for index in 0..samples.len() {
            assert!(!samples[..index].contains(&samples[index]));
        }
    }

    #[test]
    fn loads_linear_hdr_and_lights_the_correct_world_direction() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("test.hdr");
        let image = Rgb32FImage::from_fn(32, 16, |x, y| {
            if (4..12).contains(&x) && (4..12).contains(&y) {
                Rgb([8., 0.15, 0.1])
            } else {
                Rgb([0.04, 0.04, 0.04])
            }
        });
        assert!(HdrPanorama::from_image(&Rgb32FImage::new(8, 8)).is_err());
        let exr = temp.path().join("light.exr");
        image.save(&exr)?;
        assert!(HdrPanorama::open(&exr)?.sample(-Vec3::Y).x > 7.);
        let pixels = image.pixels().copied().collect::<Vec<_>>();
        image::codecs::hdr::HdrEncoder::new(std::fs::File::create(&path)?)
            .encode(&pixels, 32, 16)?;
        let panorama = Arc::new(HdrPanorama::open(&path)?);
        assert!(panorama.sample(-Vec3::Y).x > 7.);
        let settings = Lighting {
            skin_highlights: SkinHighlights::default(),
            preset: LightingPreset::Rim,
            panorama: Some(panorama),
        };
        let base = SceneLighting::new(&settings, Mat3::IDENTITY).shade(-Vec3::Y, Some([0.5, 64.]));
        assert!(base.diffuse.x > base.diffuse.y);
        assert!(base.highlight.x > base.highlight.y);
        let turned = SceneLighting::new(&settings, Mat3::from_rotation_z(PI)).shade(-Vec3::Y, None);
        assert!(base.diffuse.x > turned.diffuse.x * 2.);
        Ok(())
    }
}
