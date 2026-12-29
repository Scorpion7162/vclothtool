use image::RgbaImage;

fn centers(pixels: u32, cells: usize) -> Vec<(usize, f64, u32)> {
    (0..pixels)
        .map(|i| {
            let p = (i as f64 + 0.5) * cells as f64 / pixels as f64;
            (p as usize, p.fract(), i)
        })
        .collect()
}

fn sample(cell: usize, fraction: f64, pixels: u32) -> u32 {
    (((cell as f64 + fraction) * pixels as f64 / super::GRID as f64) as u32).min(pixels - 1)
}

pub(super) fn remap(original: &RgbaImage, layout: &super::islands::Layout) -> RgbaImage {
    let (width, height) = original.dimensions();
    let mut output = RgbaImage::new(width, height);
    let size = layout.size();
    let columns = centers(width, size[0]);
    let rows = centers(height, size[1]);
    let mut source_x = Vec::new();
    // All pixels in a packed cell share one source cell. Compute their
    // horizontal samples once and reuse them across the cell's rows.
    for ys in rows.chunk_by(|a, b| a.0 == b.0) {
        for xs in columns.chunk_by(|a, b| a.0 == b.0) {
            let Some([cx, cy]) = layout.source([xs[0].0, ys[0].0]) else {
                continue;
            };
            source_x.clear();
            source_x.extend(xs.iter().map(|&(_, fx, _)| sample(cx, fx, width)));
            for &(_, fy, y) in ys {
                let sy = sample(cy, fy, height);
                for (&(_, _, x), &sx) in xs.iter().zip(&source_x) {
                    output.put_pixel(x, y, *original.get_pixel(sx, sy));
                }
            }
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn maps_packed_pixel_centers_and_leaves_padding_transparent() {
        let mut occupied = vec![false; super::super::GRID * super::super::GRID];
        for (x0, y0, x1, y1) in [(10, 12, 15, 16), (50, 60, 54, 66)] {
            for y in y0..y1 {
                for x in x0..x1 {
                    occupied[y * super::super::GRID + x] = true;
                }
            }
        }
        let layout = super::super::islands::plan(&occupied).unwrap();
        for (width, height) in [(256, 256), (237, 93), (3, 2)] {
            let original =
                RgbaImage::from_fn(width, height, |x, y| Rgba([x as u8, y as u8, 73, 255]));
            let output = remap(&original, &layout);
            assert_eq!(output.dimensions(), original.dimensions());
            let size = layout.size();
            let mut mapped = 0;
            for y in 0..height {
                for x in 0..width {
                    let px = (x as f64 + 0.5) * size[0] as f64 / width as f64;
                    let py = (y as f64 + 0.5) * size[1] as f64 / height as f64;
                    match layout.source([px as usize, py as usize]) {
                        Some(source) => {
                            let sx = ((source[0] as f64 + px.fract()) * width as f64 / 128.) as u32;
                            let sy =
                                ((source[1] as f64 + py.fract()) * height as f64 / 128.) as u32;
                            assert_eq!(output.get_pixel(x, y), original.get_pixel(sx, sy));
                            mapped += 1;
                        }
                        None => assert_eq!(*output.get_pixel(x, y), Rgba([0, 0, 0, 0])),
                    }
                }
            }
            assert!(mapped > 0);
        }
    }
}
