use super::{Preview, TextureQuality};

// Keep room for GPUI, geometry and the compositor, then choose one supported
// tier. An instantaneous downward change is safer than waiting for device loss.
// Leave 12.5% extra headroom before promoting to avoid repeated reuploads.
fn tier(budget: u64, usage: u64, previous: u32) -> u32 {
    let available_mib = budget.saturating_sub(usage) >> 20;
    [1024u32, 512, 256]
        .into_iter()
        .find(|&mib| {
            let reserve = if previous > 0 && mib > previous { 9 } else { 8 };
            available_mib >= u64::from(mib) * reserve / 2
        })
        .unwrap_or(128)
}

#[cfg(windows)]
fn query() -> Option<(u64, u64)> {
    use windows::{
        Win32::Graphics::Dxgi::{
            CreateDXGIFactory1, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_QUERY_VIDEO_MEMORY_INFO,
            IDXGIAdapter3, IDXGIFactory1,
        },
        core::Interface,
    };
    // The worker creates its D3D11 device on the default hardware adapter.
    // Query from the editor process so already resident worker data does not
    // drive the budget up and down each time a large scene becomes visible.
    unsafe {
        let factory = CreateDXGIFactory1::<IDXGIFactory1>().ok()?;
        let adapter = factory
            .EnumAdapters1(0)
            .ok()?
            .cast::<IDXGIAdapter3>()
            .ok()?;
        let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
        adapter
            .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info)
            .ok()?;
        (info.Budget != 0).then_some((info.Budget, info.CurrentUsage))
    }
}

#[cfg(windows)]
pub(crate) fn auto_budget() -> u32 {
    use std::{
        sync::Mutex,
        time::{Duration, Instant},
    };
    static LAST: Mutex<Option<(Instant, u32)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((when, value)) = *last
        && when.elapsed() < Duration::from_secs(5)
    {
        return value;
    }
    let previous = last.map_or(0, |p| p.1);
    let value = query().map_or(
        if previous == 0 { 512 } else { previous },
        |(budget, usage)| tier(budget, usage, previous),
    );
    *last = Some((Instant::now(), value));
    value
}

// The resident cache stores the request. Only a new upload needs to
// inspect the scene to split its budget between the garment and outfit.
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Request {
    edge: usize,
    adaptive: bool,
}

fn bytes(edge: usize, (w, h): (usize, usize)) -> usize {
    let longest = w.max(h).max(edge);
    let scaled = |n: usize| ((n * edge + longest / 2) / longest).max(1);
    scaled(w) * scaled(h) * 4
}

// Reserve half for mip chains, geometry, colour and depth. The final
// packet still checks the exact allocation including the environment.
fn limits(
    edge: usize,
    budget: u32,
    active: &[(usize, usize)],
    outfit: &[(usize, usize)],
) -> [usize; 2] {
    let cap = (budget as usize) << 19;
    let cost =
        |maps: &[(usize, usize)], level| maps.iter().map(|&m| bytes(level, m)).sum::<usize>();
    let mut common = edge;
    while common > 128 && cost(active, common) + cost(outfit, common) > cap {
        common /= 2;
    }
    if common == edge || active.is_empty() || outfit.is_empty() {
        return [common; 2];
    }
    // Use any spare room first. Trade at most one mip on surrounding
    // layers, and only when it actually buys detail on the selected item.
    let mut selected = common;
    let mut other = common;
    for candidate in [common, (common / 2).max(128)] {
        let background = cost(outfit, candidate);
        while selected < edge {
            let next = cost(active, selected * 2);
            if next == cost(active, selected) || next + background > cap {
                break;
            }
            selected *= 2;
            other = candidate;
        }
        if selected > common {
            break;
        }
    }
    [selected, other]
}

impl Preview {
    pub(super) fn streamed_limit(
        &self,
        quality: TextureQuality,
        size: [usize; 2],
        zoom: f32,
        budget: u32,
    ) -> Request {
        Request {
            edge: quality.limit(size, zoom, budget),
            adaptive: quality == TextureQuality::Adaptive,
        }
    }

    pub(super) fn layer_limits(&self, request: Request, budget: u32) -> [usize; 2] {
        let edge = request.edge;
        if !request.adaptive {
            return [edge; 2];
        }
        let upper: usize = self
            .visible_layers()
            .flat_map(|layer| {
                layer
                    .texture
                    .iter()
                    .chain(layer.materials.iter().map(|m| &m.texture))
            })
            .map(|t| bytes(edge, (t.w, t.h)))
            .sum();
        if upper <= (budget as usize) << 19 {
            return [edge; 2];
        }

        let mut active = Vec::new();
        let mut outfit = Vec::new();
        for (layer, part) in self.visible_layers().enumerate() {
            let maps = if layer == 0 { &mut active } else { &mut outfit };
            let mut fallback = part.texture_override || part.triangles.len() > part.surfaces.len();
            if !part.texture_override {
                let mut used = vec![false; part.materials.len()];
                for surface in part.surfaces.iter().take(part.triangles.len()) {
                    if let Some(i) = surface.diffuse {
                        used[i] = true;
                    } else {
                        fallback = true;
                    }
                    if self.material_maps_enabled
                        && self.mode == super::RenderMode::Lit
                        && !(self.highlight_missing && surface.missing)
                    {
                        if let Some(i) = surface.normal {
                            used[i] = true;
                        }
                        if let Some(i) = surface.specular {
                            used[i] = true;
                        }
                    }
                }
                for (material, used) in part.materials.iter().zip(used) {
                    if used {
                        maps.push((material.texture.w, material.texture.h));
                    }
                }
            }
            if fallback && let Some(t) = &part.texture {
                maps.push((t.w, t.h));
            }
        }
        limits(edge, budget, &active, &outfit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_budget_reserves_headroom_and_avoids_thrashing() {
        let pick = |free: u64, last| tier((free + 256) << 20, 256 << 20, last);
        assert_eq!(pick(4096, 0), 1024);
        assert_eq!(pick(4050, 1024), 512);
        assert_eq!(pick(4200, 512), 512);
        assert_eq!(pick(4608, 512), 1024);
        assert_eq!(pick(1500, 512), 256);
        assert_eq!(tier(128, 256, 256), 128);
    }

    #[test]
    fn adaptive_maps_stream_lower_mips_under_pressure() {
        let outfit = [(4096, 4096); 12];
        assert_eq!(limits(4096, 128, &outfit, &[]), [1024; 2]);
        assert_eq!(limits(4096, 1024, &outfit, &[]), [2048; 2]);
        assert_eq!(limits(4096, 128, &[(4096, 1024); 4], &[]), [4096; 2]);
        assert_eq!(limits(512, 1024, &outfit, &[]), [512; 2]);
    }
}
