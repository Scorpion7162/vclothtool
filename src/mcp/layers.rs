use super::*;
use crate::extras::{self, MakeupLayer};
use std::path::PathBuf;

pub(super) fn tools() -> Vec<Value> {
    let path = json!({"type":"string","minLength":1});
    let mut save = json!({
        "source":{"type":"string","minLength":1,"description":"Optional .vmakeup stack. Omit layers to keep all."},
        "layers":{"type":"array","minItems":1,"maxItems":8,
            "description":"Final order bottom to top. Each layer needs a PNG, DDS or overlay YTD path, or a zero-based source index. Omit unwanted layers.",
            "items":{"type":"object","additionalProperties":false,
            "oneOf":[{"required":["path"]},{"required":["index"]}],"properties":{
                "path":path,"index":{"type":"integer","minimum":0,"maximum":7},
                "name":{"type":"string","minLength":1,"maxLength":2048},
                "opacity":{"type":"integer","minimum":0,"maximum":100},"visible":{"type":"boolean"}
            }}
        }
    });
    let mut inspect = save.clone();
    inspect["preview"] = json!({"type":"boolean","default":false});
    inspect["size"] = json!({"type":"integer","minimum":1,"maximum":2048,"description":"Maximum preview edge, default 512. Requires preview=true."});
    save["destination"] = path.clone();
    save["template"] = path;
    let mut definitions = vec![
        tool(
            "inspect_makeup",
            "Inspect source or proposed makeup layers, or set preview for a transparent PNG.",
            true,
            inspect,
            &[],
        ),
        tool(
            "save_makeup",
            "Save source or proposed layers to a new .vmakeup or transparent .png. With an mp_fm_faov_*.ytd template, destination must be a new FiveM resource folder.",
            false,
            save,
            &["destination"],
        ),
    ];
    for tool in &mut definitions {
        tool["inputSchema"]["anyOf"] = json!([{"required":["source"]},{"required":["layers"]}]);
    }
    definitions
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Layer {
    path: Option<PathBuf>,
    index: Option<usize>,
    name: Option<String>,
    opacity: Option<u8>,
    visible: Option<bool>,
}

fn open(path: &Path) -> Result<Vec<MakeupLayer>> {
    models::asset(path, &["vmakeup"])?;
    extras::open_stack(path)
}

fn compose(args: &Value) -> Result<Vec<MakeupLayer>> {
    let source = args["source"]
        .as_str()
        .map(|s| open(Path::new(s)))
        .transpose()?;
    let Some(rows) = args.get("layers") else {
        return source.context("Supply source or layers");
    };
    let rows: Vec<Layer> = serde::Deserialize::deserialize(rows)?;
    ensure!((1..=8).contains(&rows.len()), "Choose one to eight layers");
    let mut remaining = 128usize * 1024 * 1024;
    let mut layers = Vec::with_capacity(rows.len());
    for (i, row) in rows.into_iter().enumerate() {
        crate::progress::checkpoint()?;
        let mut layer = match (row.path, row.index) {
            (Some(path), None) => {
                models::asset(&path, &["png", "dds", "ytd"])?;
                let name = path
                    .file_name()
                    .context("Missing filename")?
                    .to_string_lossy()
                    .into_owned();
                MakeupLayer::new(
                    name,
                    extras::makeup_image(&path).with_context(|| format!("Reading layer {i}"))?,
                )
            }
            (None, Some(index)) => source
                .as_ref()
                .context("A layer index requires source")?
                .get(index)
                .with_context(|| format!("Source layer {index} out of range"))?
                .clone(),
            _ => anyhow::bail!("Layer {i} needs either path or index"),
        };
        remaining = remaining
            .checked_sub(layer.pixels.len())
            .context("Makeup stack exceeds 128 MiB of pixels")?;
        if let Some(name) = row.name {
            ensure!(!name.trim().is_empty(), "Empty name for layer {i}");
            layer.name = name;
        }
        layer.opacity = row.opacity.unwrap_or(layer.opacity);
        layer.visible = row.visible.unwrap_or(layer.visible);
        ensure!(
            layer.opacity <= 100
                && layer.name.len() <= 2048
                && !layer.name.chars().any(char::is_control),
            "Layer {i} requires opacity 0–100 and a name of at most 2048 UTF-8 bytes without control characters"
        );
        layers.push(layer);
    }
    Ok(layers)
}

pub(super) fn paint(
    view: &mut Preview,
    skin: Option<&Path>,
    entry: usize,
    stack: &Path,
) -> Result<()> {
    let skin = skin.context("Makeup requires a skin texture dictionary")?;
    let layers = open(stack)?;
    let painted = extras::composite_makeup(crate::texture::comparison_image(skin, entry)?, &layers);
    ensure!(
        view.set_texture_entry(entry, false, painted),
        "Choose the head diffuse texture entry"
    );
    Ok(())
}

pub(super) fn call(name: &str, args: &Value) -> Result<Value> {
    ensure!(
        args.get("size").is_none() || args["preview"] == true,
        "size requires preview"
    );
    let layers = compose(args)?;
    if name == "inspect_makeup" && args["preview"] == true {
        return textures::preview(extras::artwork(&layers, None)?, args);
    }
    let mut result = json!({"layers":layers.iter().enumerate().map(|(i, layer)| json!({
        "index":i, "name":layer.name, "opacity":layer.opacity, "visible":layer.visible,
        "width":layer.pixels.width(), "height":layer.pixels.height()
    })).collect::<Vec<_>>()});
    if name == "save_makeup" {
        let dest = Path::new(
            args["destination"]
                .as_str()
                .context("Missing destination")?,
        );
        crate::grzy::local(dest)?;
        if let Some(template) = args["template"].as_str().map(Path::new) {
            models::asset(template, &["ytd"])?;
            ensure!(
                !dest.extension().is_some_and(|ext| ["vmakeup", "png", "ytd"]
                    .iter()
                    .any(|suffix| ext.eq_ignore_ascii_case(suffix))),
                "With template, choose a new resource directory"
            );
            let slot = template
                .file_name()
                .context("Missing template filename")?
                .to_string_lossy()
                .to_ascii_lowercase();
            extras::validate_makeup_name(&slot)?;
            exports::publish_resource(dest, |path| {
                extras::export_layers(&layers, Some(template), path)
            })?;
            result["ytd"] = json!(dest.join("stream").join(slot));
        } else if dest
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("vmakeup"))
        {
            create_file(dest, |path| extras::save_stack(path, &layers))?;
        } else {
            ensure!(
                dest.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("png")),
                "Choose a .vmakeup or .png filename"
            );
            extras::export_layers(&layers, None, dest)?;
        }
        result["destination"] = json!(dest);
    }
    text_content(&result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(name: &str, args: Value) -> Result<Value> {
        let content = super::super::call(&json!({"name":name,"arguments":args}))?;
        match content["text"].as_str() {
            Some(text) => Ok(serde_json::from_str(text)?),
            None => Ok(content),
        }
    }

    #[test]
    fn layers_round_trip_preview_and_build() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = |f: &str| tmp.path().join(f);
        let red = path("red.png");
        let blue = path("blue.png");
        image::RgbaImage::from_fn(16, 8, |x, _| {
            image::Rgba([255, 0, 0, if x < 8 { 255 } else { 0 }])
        })
        .save(&red)?;
        image::RgbaImage::from_pixel(8, 4, image::Rgba([0, 0, 255, 128])).save(&blue)?;
        let saved = path("base.vmakeup");
        let create =
            json!({"destination":saved,"layers":[{"path":red},{"path":blue,"visible":false}]});
        let base = run("save_makeup", create.clone())?;
        assert!(run("save_makeup", create).is_err());
        let check = run("inspect_makeup", json!({"source":saved}))?;
        assert_eq!(base["layers"], check["layers"]);
        let edited = path("edited.vmakeup");
        let settings = run(
            "save_makeup",
            json!({"source":saved,"destination":edited,
            "layers":[{"index":1,"visible":true,"name":"Tint","opacity":50},{"index":0}]}),
        )?;
        assert_eq!(settings["layers"][0]["name"], "Tint");
        assert_eq!(settings["layers"][1]["name"], "red.png");
        let image = run(
            "inspect_makeup",
            json!({"source":edited,"preview":true,"size":8}),
        )?;
        assert_eq!(image["mimeType"], "image/png");
        let png = STANDARD.decode(image["data"].as_str().unwrap())?;
        let preview = image::load_from_memory(&png)?.to_rgba8();
        assert_eq!(preview.dimensions(), (8, 4));
        assert_eq!(preview.get_pixel(7, 0).0, [0, 0, 255, 64]);
        let dest = path("flattened.png");
        let export = json!({"source":edited,"destination":dest});
        run("save_makeup", export.clone())?;
        assert!(run("save_makeup", export).is_err());
        let flat = image::open(&dest)?.to_rgba8();
        assert_eq!(flat.get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert_eq!(flat.get_pixel(15, 0).0, [0, 0, 255, 64]);
        let slot = "mp_fm_faov_eyebrowm_006";
        let template = path(&format!("{slot}.ytd"));
        crate::texture::write_overlay_ytd(&red, slot, &template)?;
        let dds = path("source.dds");
        crate::texture::TextureEditor::export_entry_dds(&template, 0, &dds)?;
        let metadata = run(
            "inspect_makeup",
            json!({"layers":[{"path":template},{"path":dds}]}),
        )?;
        assert_eq!(metadata["layers"][0]["width"], 16);
        assert_eq!(metadata["layers"][1]["height"], 8);
        let mut view = crate::preview::viewport_triangle();
        assert!(paint(&mut view, None, 0, &edited).is_err());
        assert!(paint(&mut view, Some(&template), 1, &edited).is_err());
        paint(&mut view, Some(&template), 0, &edited)?;
        let resource = path("output");
        let build = json!({"source":edited,"template":template,"destination":resource});
        let built = run("save_makeup", build.clone())?;
        assert!(run("save_makeup", build).is_err());
        assert!(resource.join("fxmanifest.lua").is_file());
        let ytd = Path::new(built["ytd"].as_str().unwrap());
        assert_eq!(extras::makeup_image(ytd)?.dimensions(), (16, 8));
        let removed = run(
            "inspect_makeup",
            json!({"source":saved,"layers":[{"index":1}]}),
        )?;
        assert_eq!(removed["layers"].as_array().unwrap().len(), 1);
        assert_eq!(removed["layers"][0]["visible"], false);
        assert!(
            run(
                "inspect_makeup",
                json!({"source":saved,"layers":[{"index":2}]})
            )
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn invalid_layers_leave_no_output() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("alpha.png");
        let dest = tmp.path().join("bad.vmakeup");
        image::RgbaImage::from_pixel(4, 4, image::Rgba([4, 5, 6, 128])).save(&path)?;
        for layers in [
            json!([]),
            json!([{}]),
            json!([{"index":0}]),
            json!([{"path":path,"index":0}]),
            json!([{"path":path,"opacity":101}]),
            json!([{"path":path,"visible":1}]),
            json!([{"path":path,"name":"\n"}]),
            json!([{"path":path,"name":"🌸".repeat(513)}]),
            json!(vec![json!({"path":path}); 9]),
        ] {
            assert!(run("save_makeup", json!({"layers":layers,"destination":dest})).is_err());
            assert!(!dest.exists());
        }
        let png = tmp.path().join("blank.png");
        assert!(
            run(
                "save_makeup",
                json!({"destination":png,"layers":[{"path":path,"opacity":0}]})
            )
            .is_err()
        );
        assert!(!png.exists());
        assert!(run("inspect_makeup", json!({})).is_err());
        assert!(run("inspect_makeup", json!({"size":4,"layers":[{"path":path}]})).is_err());
        assert!(run("inspect_makeup", json!({"source":path})).is_err());
        let token = crate::progress::Cancellation::default();
        token.cancel();
        let cancelled = crate::progress::with_cancellation(Some(token), || {
            run(
                "save_makeup",
                json!({"layers":[{"path":path}],"destination":dest}),
            )
        });
        assert!(cancelled.is_err() && !dest.exists());
        Ok(())
    }
}
