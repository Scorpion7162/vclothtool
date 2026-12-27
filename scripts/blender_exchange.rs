use super::Preview;
use anyhow::{Result, ensure};
use std::process::Command;

#[test]
#[ignore = "Requires Blender 5.3 in PATH or BLENDER_EXE"]
fn blender_exchange() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let run = |mode: &str| -> Result<()> {
        let blender = std::env::var_os("BLENDER_EXE").unwrap_or_else(|| "blender".into());
        let status = Command::new(blender)
            .args([
                "--background",
                "--factory-startup",
                "--disable-autoexec",
                "--python-exit-code",
                "1",
                "--python",
                "scripts/blender_exchange.py",
                "--",
                mode,
            ])
            .arg(dir.path())
            .status()?;
        ensure!(status.success(), "Blender {mode} failed");
        Ok(())
    };
    run("generate")?;
    let mut mesh = Preview::load(&dir.path().join("vest.obj"), None)?;
    assert_eq!(mesh.triangles.len(), 96);
    mesh.set_texture(image::RgbaImage::from_pixel(
        4,
        4,
        image::Rgba([240, 0, 0, 255]),
    ));
    assert!(
        mesh.render(0., 0., 1., 128, 128)
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[0] > 100)
    );
    for (name, count) in [("posed", 2), ("cloth", 8)] {
        let mut first = None;
        for i in 1..=count {
            let path = dir.path().join(name).join(format!("frame_{i:06}.obj"));
            let mut frame = Preview::load(&path, None)?;
            assert_eq!(frame.triangles, mesh.triangles);
            assert_eq!(frame.vertices.len(), mesh.vertices.len());
            for (v, rest) in frame.vertices.iter().zip(&mesh.vertices) {
                assert_eq!(v[3..], rest[3..], "{name} frame {i} UV mismatch");
            }
            frame.set_texture(image::RgbaImage::from_fn(16, 16, |x, y| {
                image::Rgba([(x * 16) as u8, (y * 16) as u8, 200, 255])
            }));
            let image = frame.render(0., 0., 1., 128, 128);
            assert!(image.as_chunks::<4>().0.iter().any(|p| p[3] != 0));
            if i == 1 {
                first = Some(image);
            } else if i == count {
                let changed = image
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(first.as_ref().unwrap().as_chunks::<4>().0.iter())
                    .filter(|(a, b)| a != b)
                    .count();
                assert!(changed > 100, "{name} changed just {changed} pixels");
            }
        }
    }
    mesh.export_obj(&dir.path().join("returned.obj"))?;
    run("verify")
}
