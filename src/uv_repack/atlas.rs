use image::RgbaImage;

pub(super) fn remap(original: &RgbaImage, layout: &super::islands::Layout) -> RgbaImage {
    let (width, height) = original.dimensions();
    let mut output = RgbaImage::new(width, height);
    let size = layout.size();
    for y in 0..height {
        for x in 0..width {
            let px = (x as f64 + 0.5) * size[0] as f64 / width as f64;
            let py = (y as f64 + 0.5) * size[1] as f64 / height as f64;
            let cell = [px.floor() as usize, py.floor() as usize];
            if let Some(source) = layout.source(cell) {
                let sx = ((source[0] as f64 + px.fract()) * width as f64 / super::GRID as f64)
                    .floor() as u32;
                let sy = ((source[1] as f64 + py.fract()) * height as f64 / super::GRID as f64)
                    .floor() as u32;
                output.put_pixel(
                    x,
                    y,
                    *original.get_pixel(sx.min(width - 1), sy.min(height - 1)),
                );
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
        let original = RgbaImage::from_fn(256, 256, |x, y| Rgba([x as u8, y as u8, 73, 255]));
        let output = remap(&original, &layout);
        assert_eq!(output.dimensions(), original.dimensions());
        let size = layout.size();
        let mut mapped = 0;
        for y in 0..256 {
            for x in 0..256 {
                let px = (x as f64 + 0.5) * size[0] as f64 / 256.0;
                let py = (y as f64 + 0.5) * size[1] as f64 / 256.0;
                match layout.source([px as usize, py as usize]) {
                    Some(source) => {
                        let sx = ((source[0] as f64 + px.fract()) * 2.0) as u32;
                        let sy = ((source[1] as f64 + py.fract()) * 2.0) as u32;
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
