use anyhow::{Context, Result, ensure};
use std::{path::Path, process::Command};

/// The executable comes only from the explicit editor picker, never a layer archive.
pub(crate) fn launch(program: &Path, png: &Path) -> Result<()> {
    ensure!(program.is_absolute(), "Choose an absolute editor path");
    let program = program.canonicalize().context("Finding image editor")?;
    ensure!(
        program.is_file()
            && program
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("exe")),
        "Choose an image editor executable"
    );
    let image = png.canonicalize().context("Finding linked image")?;
    ensure!(image.is_file(), "Choose a linked image file");
    super::TextureEditor::linked_format(&image)?;

    // Start the waiter before launching so a thread creation failure cannot orphan a child.
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("texture editor".into())
        .spawn(move || {
            let child = Command::new(program).arg(image).spawn();
            match child {
                Ok(mut child) => {
                    let _ = tx.send(Ok(()));
                    let _ = child.wait();
                }
                Err(error) => {
                    let _ = tx.send(Err(error));
                }
            }
        })?;
    rx.recv()
        .context("Image editor launcher stopped")?
        .context("Starting image editor")
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};
    use std::{
        fs,
        os::windows::process::CommandExt,
        time::{Duration, Instant},
    };

    #[test]
    fn editor_receives_only_the_linked_png() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let exe = dir.join("Test editor Ω.exe");
        let png = dir.join("衣装 & details.PNG");
        let expected = RgbaImage::from_pixel(3, 2, Rgba([1, 2, 3, 255]));
        expected.save(dir.join("change.png"))?;
        RgbaImage::new(3, 2).save(&png)?;
        fs::write(
            dir.join("helper.rs"),
            r#"
            #![windows_subsystem = "windows"]
            fn main() {
                let args: Vec<_> = std::env::args_os().collect();
                assert_eq!(args.len(), 2);
                let path = std::path::Path::new(&args[1]);
                let dir = path.parent().unwrap();
                std::fs::copy(dir.join("change.png"), path).unwrap();
                std::fs::write(dir.join("finished"), []).unwrap();
            }
        "#,
        )?;
        let output = Command::new("rustc")
            .current_dir(dir)
            .creation_flags(0x08000000)
            .args(["helper.rs", "-o"])
            .arg(&exe)
            .output()?;
        ensure!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let bad = dir.join("bad.png");
        fs::write(&bad, b"not a png")?;
        assert!(launch(&exe, &bad).is_err());
        assert!(launch(Path::new("editor.exe"), &png).is_err());
        assert!(launch(&bad, &png).is_err());
        let wrong = dir.join("wrong.txt");
        fs::copy(&png, &wrong)?;
        assert!(launch(&exe, &wrong).is_err());
        launch(&exe, &png)?;
        let start = Instant::now();
        while !dir.join("finished").is_file() {
            ensure!(
                start.elapsed() < Duration::from_secs(15),
                "Editor handoff timed out"
            );
            std::thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(image::open(&png)?.into_rgba8(), expected);
        Ok(())
    }
}
