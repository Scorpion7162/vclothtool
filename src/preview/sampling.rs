//! Software rendering uses the authored chain where available. Missing
//! levels live only for this draw, never in the project or texture editor.
use super::{
    Texture,
    gpu_frame::{Image, mip_bytes},
};
use glam::{Vec2, Vec4};
use std::collections::HashMap;

#[derive(Clone, Copy)]
pub(super) struct Level<'a> {
    w: usize,
    h: usize,
    data: &'a [u8],
}

impl<'a> Level<'a> {
    pub(super) fn base(t: &'a Texture) -> Self {
        Self {
            w: t.w,
            h: t.h,
            data: &t.data,
        }
    }
    fn mip(m: &'a Image) -> Self {
        Self {
            w: m.width as usize,
            h: m.height as usize,
            data: &m.rgba,
        }
    }
    pub(super) fn filtered(&self, uv: Vec2, cutout: bool) -> glam::Vec4 {
        let p = (uv - uv.floor()) * Vec2::new(self.w as f32, self.h as f32) - Vec2::splat(0.5);
        let base = p.floor();
        let f = p - base;
        // Wrapped UVs place the lower tap in [-1, size - 1]. Both taps
        // can cross the seam by at most one texel, even for a 1x1 mip.
        let taps = |coord: f32, size: usize| {
            let first = if coord < 0. {
                size - 1
            } else {
                // Very large images may round away the half-texel offset.
                let i = coord as usize;
                if i >= size { i % size } else { i }
            };
            (first, if first + 1 == size { 0 } else { first + 1 })
        };
        let (x, next_x) = taps(base.x, self.w);
        let (y, next_y) = taps(base.y, self.h);
        let row = |y: usize| {
            let at = |x: usize| {
                let i = (y * self.w + x) * 4;
                let [r, g, b, a]: [u8; 4] = self.data[i..i + 4].try_into().unwrap();
                // Diffuse alpha controls coverage. Map alpha carries data,
                // including the falloff used by the specular shader.
                if cutout && a < 32 {
                    return glam::Vec4::ZERO;
                }
                glam::Vec4::new(
                    r as f32,
                    g as f32,
                    b as f32,
                    if cutout { 1. } else { a as f32 },
                )
            };
            at(x).lerp(at(next_x), f.x)
        };
        row(y).lerp(row(next_y), f.y)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Filter<'a> {
    original: &'a Texture,
    low: Level<'a>,
    high: Level<'a>,
    fraction: f32,
    base: bool,
    step: Vec2,
    taps: u32,
}

impl Filter<'_> {
    pub(super) fn sample(self, uv: Vec2) -> Vec4 {
        if self.taps == 1 {
            return self.trilinear(uv);
        }
        let mut sum = Vec4::ZERO;
        for i in 0..self.taps {
            let offset = i as f32 - (self.taps - 1) as f32 * 0.5;
            sum += self.trilinear(uv + self.step * offset);
        }
        sum / self.taps as f32
    }

    fn trilinear(self, uv: Vec2) -> Vec4 {
        let low = self.low.filtered(uv, false);
        if self.fraction == 0. {
            low
        } else {
            low.lerp(self.high.filtered(uv, false), self.fraction)
        }
    }

    pub(super) fn diffuse(self, uv: Vec2) -> [u8; 4] {
        if self.base && self.taps == 1 {
            return self.original.diffuse_sample(uv);
        }
        let exact = self.original.sample(uv);
        if exact[3] < 32 {
            return exact;
        }
        let sample = self.sample(uv);
        // Match viewport.hlsl. Lower levels may mix invisible padding into
        // the silhouette, so re-filter partial coverage from visible taps.
        if sample.w < 254.999 {
            return self.original.diffuse_sample(uv);
        }
        let [r, g, b] = sample.truncate().round().to_array();
        [r as u8, g as u8, b as u8, exact[3]]
    }
}

pub(super) const MAX_ANISOTROPY: u32 = 4;

// Singular axes of the screen-to-texel transform. Compute once per
// triangle and map, even when the projected weave is diagonal on screen.
fn footprint(dx: Vec2, dy: Vec2, size: Vec2) -> (f32, Vec2, u32) {
    let x = dx * size;
    let y = dy * size;
    let a = x.x * x.x + y.x * y.x;
    let b = x.x * x.y + y.x * y.y;
    let c = x.y * x.y + y.y * y.y;
    let spread = (a - c).hypot(2. * b);
    let major = ((a + c + spread) * 0.5).sqrt();
    if major <= 1. || !major.is_finite() {
        return (0., Vec2::ZERO, 1);
    }
    let minor = (x.perp_dot(y).abs() / major).max(1.);
    let taps = (major / minor).round().clamp(1., MAX_ANISOTROPY as f32) as u32;
    if taps == 1 {
        return (major.log2(), Vec2::ZERO, 1);
    }
    let axis = if a >= c {
        Vec2::new(spread + (a - c), 2. * b)
    } else {
        Vec2::new(2. * b, spread + (c - a))
    }
    .normalize_or_zero();
    let spacing = major / taps as f32;
    (minor.max(spacing).log2(), axis * spacing / size, taps)
}

#[derive(Default)]
pub(super) struct Cache {
    tails: HashMap<*const Texture, Vec<Image>>,
    bytes: usize,
}
impl Cache {
    fn extend(&mut self, t: &Texture) {
        let key = std::ptr::from_ref(t);
        if self.tails.contains_key(&key) {
            return;
        }
        let mut tail = Vec::new();
        let mut level = t
            .mips
            .last()
            .map(Level::mip)
            .unwrap_or_else(|| Level::base(t));
        let extra = mip_bytes(level.w, level.h) - level.w * level.h * 4;
        if self.bytes + extra <= 32 << 20 {
            self.bytes += extra;
            while level.w > 1 || level.h > 1 {
                let (w, h) = (level.w as u32, level.h as u32);
                let src =
                    image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(w, h, level.data).unwrap();
                let next = image::imageops::thumbnail(&src, (w / 2).max(1), (h / 2).max(1));
                tail.push(Image::from(next));
                level = Level::mip(tail.last().unwrap());
            }
        }
        self.tails.insert(key, tail);
    }

    pub(super) fn filters<'a>(
        &'a mut self,
        maps: [Option<&'a Texture>; 3],
        uv: [Vec2; 3],
        ab: Vec2,
        ac: Vec2,
        area: f32,
        pick: bool,
    ) -> [Option<Filter<'a>>; 3] {
        let du = uv[1] - uv[0];
        let dv = uv[2] - uv[0];
        let dx = (du * ac.y - dv * ab.y) / area;
        let dy = (dv * ab.x - du * ac.x) / area;
        let plans = maps.map(|map| {
            map.map(|t| {
                let size = Vec2::new(t.w as f32, t.h as f32);
                let (lod, step, taps) = if pick {
                    (0., Vec2::ZERO, 1)
                } else {
                    footprint(dx, dy, size)
                };
                let lod = lod.min(t.w.max(t.h).ilog2() as f32);
                if lod > t.mips.len() as f32 {
                    self.extend(t)
                }
                (t, lod, step, taps)
            })
        });
        plans.map(|plan| {
            plan.map(|(t, lod, step, taps)| {
                let tail = if lod > t.mips.len() as f32 {
                    self.tails[&std::ptr::from_ref(t)].as_slice()
                } else {
                    &[]
                };
                let lod = lod.min((t.mips.len() + tail.len()) as f32);
                let at = |i: usize| {
                    if i == 0 {
                        Level::base(t)
                    } else if i <= t.mips.len() {
                        Level::mip(&t.mips[i - 1])
                    } else {
                        Level::mip(&tail[i - 1 - t.mips.len()])
                    }
                };
                Filter {
                    original: t,
                    low: at(lod.floor() as usize),
                    high: at(lod.ceil() as usize),
                    fraction: lod.fract(),
                    base: lod == 0.,
                    step,
                    taps,
                }
            })
        })
    }
}

#[cfg(test)]
pub(super) fn weave() -> image::RgbaImage {
    image::RgbaImage::from_fn(64, 64, |x, y| {
        image::Rgba([(x % 2 * 255) as u8, (y / 2 % 2 * 255) as u8, 0, 255])
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview::{Preview, RenderMode};
    use image::{Rgba, RgbaImage};

    #[test]
    fn wrapped_sampling_preserves_texels_and_bilinear_seams() {
        for (w, h) in [(1, 1), (2, 3), (7, 11)] {
            let t = Preview::image_texture(RgbaImage::from_fn(w, h, |x, y| {
                Rgba([x as u8, y as u8, 0, 255])
            })).unwrap();
            let coords = [-100.75, -1., -0.3, -1e-12, 0., 0.4, 0.99999994, 1., 7.5];
            for u in coords {
                for v in coords {
                    let uv = Vec2::new(u, v);
                    let exact = |x: f32, size: u32| (x.rem_euclid(1.) * size as f32) as u32 % size;
                    assert_eq!(t.sample(uv), [exact(u, w) as u8, exact(v, h) as u8, 0, 255]);
                    let axis = |x: f32, size: u32| {
                        let p = (x - x.floor()) * size as f32 - 0.5;
                        let i = (p.floor() as i32).rem_euclid(size as i32) as u32;
                        let f = p - p.floor();
                        i as f32 * (1. - f) + ((i + 1) % size) as f32 * f
                    };
                    let expected = Vec4::new(axis(u, w), axis(v, h), 0., 255.);
                    assert!(t.filtered(uv, false).abs_diff_eq(expected, 0.0001));
                }
            }
        }
    }
    fn filter<'a>(cache: &'a mut Cache, t: &'a Texture, scale: f32, pick: bool) -> Filter<'a> {
        cache.filters(
            [Some(t), None, None],
            [Vec2::ZERO, Vec2::X * scale, Vec2::Y * scale],
            Vec2::X,
            Vec2::Y,
            1.,
            pick,
        )[0]
        .unwrap()
    }

    #[test]
    fn oblique_weave_keeps_detail_across_the_short_axis() {
        let t = Preview::image_texture(super::weave()).unwrap();
        let mut cache = Cache::default();
        for angle in [
            0.0_f32,
            std::f32::consts::FRAC_PI_4,
            std::f32::consts::FRAC_PI_2,
        ] {
            let (s, c) = angle.sin_cos();
            let f = cache.filters(
                [Some(&t), None, None],
                [
                    Vec2::ZERO,
                    Vec2::new(4. * c, s) / 64.,
                    Vec2::new(-4. * s, c) / 64.,
                ],
                Vec2::X,
                Vec2::Y,
                1.,
                false,
            )[0]
            .unwrap();
            for (row, green) in [(0., 0), (2., 255)] {
                let uv = Vec2::new(0.5, row + 0.5) / 64.;
                let [r, g, _, _] = f.diffuse(uv);
                assert!(
                    r.abs_diff(128) <= 1 && g.abs_diff(green) <= 1,
                    "{angle} {r} {g}"
                );
            }
        }
    }

    #[test]
    fn software_lod_preserves_authored_levels_and_picking() {
        let mut t =
            Preview::image_texture(RgbaImage::from_pixel(4, 4, Rgba([30, 60, 90, 255]))).unwrap();
        t.mips
            .push(RgbaImage::from_pixel(2, 2, Rgba([70, 140, 210, 255])).into());
        let mut cache = Cache::default();
        let point = Vec2::new(-0.25, 0.75);
        assert_eq!(
            filter(&mut cache, &t, 0.25, false).diffuse(point),
            [30, 60, 90, 255]
        );
        assert_eq!(
            filter(&mut cache, &t, 2f32.sqrt() / 4., false).diffuse(point),
            [50, 100, 150, 255]
        );
        assert_eq!(
            filter(&mut cache, &t, 1., true).diffuse(point),
            [30, 60, 90, 255]
        );
        assert_eq!(cache.bytes, 0);
        for _ in 0..2 {
            assert_eq!(
                filter(&mut cache, &t, 1., false).diffuse(point),
                [70, 140, 210, 255]
            );
            assert_eq!(cache.bytes, 4);
        }
    }
    #[test]
    fn shrinking_cutouts_keeps_base_coverage_and_ignores_hidden_rgb() {
        let t = Preview::image_texture(
            RgbaImage::from_raw(2, 1, vec![255, 0, 0, 0, 0, 255, 10, 255]).unwrap(),
        )
        .unwrap();
        let mut cache = Cache::default();
        let f = filter(&mut cache, &t, 1., false);
        assert_eq!(f.diffuse(Vec2::new(0.25, 0.))[3], 0);
        assert_eq!(f.diffuse(Vec2::new(-0.25, 0.)), [0, 255, 10, 255]);
        assert!(f.sample(Vec2::ZERO).x > 100.);
    }

    #[test]
    fn software_render_minifies_repeating_stripes() {
        let mut view = crate::preview::tests::viewport_triangle();
        view.mode = RenderMode::Unlit;
        view.texture = Preview::image_texture(RgbaImage::from_fn(256, 256, |x, _| {
            Rgba([if x % 2 == 0 { 0 } else { 255 }, 0, 0, 255])
        }));
        let pixels = view.render(0., 0., 1., 64, 64);
        let visible: Vec<_> = pixels.chunks_exact(4).filter(|p| p[3] == 255).collect();
        assert!(visible.len() > 100);
        assert!(visible.iter().all(|p| p[0].abs_diff(128) <= 1));
    }

    #[test]
    fn image_budget_never_reduces_inspection_texels() {
        let mut view = Preview::default();
        view.texture = Preview::image_texture(RgbaImage::new(1024, 1024));
        assert!(!view.image_fits_gpu([4096, 2640], 128));
        assert!(view.image_fits_gpu([4096, 2640], 256));
    }
}
