use super::*;
use crate::texture::{self, TextureEditor};
use image::RgbaImage;
use std::path::PathBuf;

const SOURCES: &[&str] = &["ytd", "ydd", "png", "jpg", "jpeg", "dds"];

pub(super) fn tools() -> Vec<Value> {
    let path = json!({"type":"string","minLength":1});
    let index = json!({"type":"integer","minimum":0});
    let byte = json!({"type":"integer","minimum":0,"maximum":255});
    let limit = json!({"type":"integer","minimum":1,"maximum":500,"default":100});
    let pair = |value: Value| json!({"type":"array","minItems":2,"maxItems":2,"items":value});
    let operations = json!({
        "type":"array","minItems":1,"maxItems":256,
        "description":"Ordered edits. paint/restore take UV points and pixel radius, paint also takes rgba. replace adds a matching image path. set takes layer and name, visible or opacity. move takes layer and to. remove takes layer. half, undo and redo take no fields.",
        "items":{"type":"object","additionalProperties":false,"required":["op"],"properties":{
            "op":{"type":"string","enum":["paint","restore","replace","half","set","move","remove","undo","redo"]},
            "points":{"type":"array","minItems":1,"maxItems":4096,"items":pair(json!({"type":"number"}))},
            "radius":{"type":"integer","minimum":0,"maximum":4096},
            "rgba":{"type":"array","minItems":4,"maxItems":4,"items":byte},
            "path":path,"layer":index,"to":index,"name":{"type":"string","minLength":1,"maxLength":1024},
            "visible":{"type":"boolean"},"opacity":byte
        }}
    });
    vec![
        tool(
            "inspect_texture",
            "List Legacy YTD or embedded YDD descriptors. Give a zero-based entry to inspect pixels and page .vclayers layers. Also accepts PNG, JPEG or DDS. Sample [x,y] pixels or compare equal-sized images.",
            true,
            json!({
                "source":path,"entry":index,"stack":path,"compare":path,"compare_entry":index,
                "samples":{"type":"array","minItems":1,"maxItems":256,"items":pair(index.clone())},
                "offset":index,"limit":limit
            }),
            &["source"],
        ),
        tool(
            "preview_texture",
            "Return a PNG of a Legacy YTD/YDD entry (default 0), PNG, JPEG or DDS. Optional stack applies .vclayers. Give compare for an RGBA difference map.",
            true,
            json!({
                "source":path,"entry":index,"stack":path,"compare":path,"compare_entry":index,
                "channel":{"type":"string","enum":["rgba","rgb","red","green","blue","alpha"]},
                "size":{"type":"integer","minimum":1,"maximum":2048,"default":512}
            }),
            &["source"],
        ),
        tool(
            "edit_texture",
            "Edit one Legacy YTD/YDD entry (default 0), optionally over a .vclayers stack. Write a new .vclayers, matching container, PNG or original unedited DDS. For a PNG/JPEG/DDS source supply texture_name to create a BC3 YTD.",
            false,
            json!({
                "source":path,"destination":path,"entry":index,"stack":path,"operations":operations,
                "texture_name":{"type":"string","minLength":1,"maxLength":127,"pattern":"^[A-Za-z0-9_]+$"}
            }),
            &["source", "destination"],
        ),
    ]
}

#[derive(serde::Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Operation {
    Paint {
        points: Vec<[f32; 2]>,
        radius: u32,
        rgba: [u8; 4],
    },
    Restore {
        points: Vec<[f32; 2]>,
        radius: u32,
    },
    Replace {
        path: PathBuf,
    },
    Half {},
    Set {
        layer: usize,
        name: Option<String>,
        visible: Option<bool>,
        opacity: Option<u8>,
    },
    Move {
        layer: usize,
        to: usize,
    },
    Remove {
        layer: usize,
    },
    Undo {},
    Redo {},
}

fn stroke(
    editor: &mut TextureEditor,
    points: &[[f32; 2]],
    radius: u32,
    color: Option<[u8; 4]>,
) -> Result<()> {
    ensure!(
        (1..=4096).contains(&points.len()) && radius <= 4096,
        "Invalid stroke length or radius"
    );
    ensure!(
        points.iter().flatten().all(|v| v.is_finite()),
        "Expected finite UV coordinates"
    );
    if let Some(color) = color {
        editor.paint(points[0], radius, color);
    } else {
        editor.restore(points[0], radius);
    }
    for &point in &points[1..] {
        editor.extend_stroke(point);
    }
    Ok(())
}

fn apply(editor: &mut TextureEditor, op: Operation, remaining: &mut u64) -> Result<()> {
    use Operation::*;
    match op {
        Paint {
            points,
            radius,
            rgba,
        } => stroke(editor, &points, radius, Some(rgba))?,
        Restore { points, radius } => stroke(editor, &points, radius, None)?,
        Replace { path } => {
            models::asset(&path, &["png", "jpg", "jpeg", "dds"])?;
            ensure!(
                editor.linked_index(&path).is_none(),
                "Image already added to this stack"
            );
            let (w, h) = editor.dimensions();
            *remaining = remaining
                .checked_sub(u64::from(w) * u64::from(h) * 4)
                .context("Replacement images exceed 256 MiB")?;
            editor.reload_external_image(&path)?;
        }
        Half {} => ensure!(editor.optimize(), "Cannot halve this resolution again"),
        Set {
            layer,
            name,
            visible,
            opacity,
        } => {
            let target = editor.layers().get(layer).context("Layer out of range")?;
            ensure!(
                name.is_some() || visible.is_some() || opacity.is_some(),
                "Specify name, visible or opacity"
            );
            ensure!(
                opacity.is_none() || target.supports_opacity(),
                "Resolution layers cannot fade"
            );
            if let Some(name) = &name {
                ensure!(
                    !name.trim().is_empty() && name.len() <= 1024,
                    "Layer name must be 1–1024 bytes"
                );
            }
            ensure!(
                editor.set_layer(layer, name, visible, opacity),
                "Set must change at least one layer property"
            );
        }
        Move { layer, to } => ensure!(
            editor.move_layer(layer, to),
            "Choose two distinct valid layers"
        ),
        Remove { layer } => ensure!(editor.remove_layer(layer), "Layer out of range"),
        Undo {} => {
            ensure!(editor.can_undo(), "Nothing to undo");
            editor.undo();
        }
        Redo {} => {
            ensure!(editor.can_redo(), "Nothing to redo");
            editor.redo();
        }
    }
    Ok(())
}

fn container(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ytd") || ext.eq_ignore_ascii_case("ydd"))
}

fn open(source: &Path, entry: usize, stack: Option<&str>) -> Result<TextureEditor> {
    let mut editor = TextureEditor::open_entry(source, entry)?;
    if let Some(stack) = stack {
        models::asset(Path::new(stack), &["vclayers"])?;
        editor.load_stack(Path::new(stack))?;
    }
    Ok(editor)
}

fn edit(source: &Path, entry: usize, args: &Value) -> Result<Value> {
    let destination = Path::new(
        args["destination"]
            .as_str()
            .context("Expected destination")?,
    );
    crate::grzy::local(destination)?;
    ensure!(
        project::store::unlinked(destination)?.is_none(),
        "Destination already exists"
    );
    let ext = destination
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    ensure!(
        matches!(ext.as_str(), "ytd" | "ydd" | "vclayers" | "png" | "dds"),
        "Choose .ytd, .ydd, .vclayers, .png or .dds"
    );
    // Desktop image writers can replace a file. Stage first, then publish to a new name.
    let parent = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let dir = tempfile::tempdir_in(parent)?;
    let output = tempfile::TempPath::try_from_path(dir.path().join(format!("texture.{ext}")))?;
    let mut report = json!({"destination":destination});
    if let Some(name) = args["texture_name"].as_str() {
        ensure!(
            !container(source)
                && ext == "ytd"
                && ["entry", "stack", "operations"]
                    .iter()
                    .all(|k| args.get(*k).is_none()),
            "Create a YTD with only source image, destination and texture_name"
        );
        texture::write_clothing_ytd(source, name, &output)?;
        report["texture_name"] = json!(name);
    } else if !container(source) {
        anyhow::bail!("Choose a YTD/YDD or supply texture_name to convert an image");
    } else if ext == "dds" {
        ensure!(
            args.get("stack").is_none() && args.get("operations").is_none(),
            "DDS exports original mipmaps only. Flatten edits to a new YTD/YDD first"
        );
        let dds = TextureEditor::export_entry_dds(source, entry, &output)?;
        report["mipmaps"] = json!(dds.mipmaps);
        report["source_mipmaps"] = json!(dds.source_mipmaps);
    } else {
        let mut editor = open(source, entry, args["stack"].as_str())?;
        if let Some(ops) = args.get("operations") {
            let ops = ops.as_array().context("Expected operations array")?;
            ensure!((1..=256).contains(&ops.len()), "Supply 1–256 operations");
            let mut remaining = 256 << 20;
            for (i, op) in ops.iter().enumerate() {
                crate::progress::checkpoint()?;
                crate::progress::report(format_args!("Texture edit {} of {}", i + 1, ops.len()));
                serde::Deserialize::deserialize(op)
                    .map_err(anyhow::Error::from)
                    .and_then(|op| apply(&mut editor, op, &mut remaining))
                    .with_context(|| format!("operations[{i}]"))?;
            }
        }
        match ext.as_str() {
            "png" => editor.export_png(&output)?,
            "vclayers" => editor.save_stack(&output)?,
            _ => editor.save(&output)?,
        }
        report["dimensions"] = json!(editor.dimensions());
        report["layers"] = json!(editor.layers().len());
    }
    crate::progress::begin_commit()?;
    output.persist_noclobber(destination)?;
    text_content(&report)
}

fn pixels(path: &Path, entry: usize) -> Result<RgbaImage> {
    if container(path) {
        texture::comparison_image(path, entry)
    } else {
        ensure!(entry == 0, "Loose images have only entry 0");
        TextureEditor::variation_pixels(path)
    }
}

pub(super) fn preview(mut image: RgbaImage, args: &Value) -> Result<Value> {
    let size = args["size"].as_u64().unwrap_or(512);
    ensure!((1..=2048).contains(&size), "Expected size from 1 to 2048");
    let size = size as u32;
    if image.width().max(image.height()) > size {
        image = image::DynamicImage::ImageRgba8(image)
            .thumbnail(size, size)
            .into_rgba8();
    }
    match args["channel"].as_str().unwrap_or("rgba") {
        "rgba" => (),
        "rgb" => image.pixels_mut().for_each(|p| p[3] = 255),
        channel => {
            let n = ["red", "green", "blue", "alpha"]
                .iter()
                .position(|s| *s == channel)
                .context("Unknown channel")?;
            for p in image.pixels_mut() {
                p.0 = [p[n], p[n], p[n], 255];
            }
        }
    }
    let mut png = std::io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png)?;
    let mut result = json!({"type":"image","mimeType":"image/png"});
    result["data"] = Value::String(STANDARD.encode(png.into_inner()));
    Ok(result)
}

pub(super) fn call(name: &str, args: &Value) -> Result<Value> {
    let source = Path::new(args["source"].as_str().context("Expected source")?);
    models::asset(source, SOURCES)?;
    let entry = args["entry"].as_u64().unwrap_or(0) as usize;
    if name == "edit_texture" {
        return edit(source, entry, args);
    }
    let (offset, limit) = page_args(args, 100, 500)?;
    let (offset, limit) = (offset as usize, limit as usize);
    let next = |total| (offset.saturating_add(limit) < total).then(|| offset + limit);
    let stack = args["stack"].as_str();
    let compare = args["compare"].as_str();
    ensure!(
        compare.is_some() || args.get("compare_entry").is_none(),
        "compare_entry requires compare"
    );
    if name == "inspect_texture"
        && container(source)
        && stack.is_none()
        && compare.is_none()
        && args.get("entry").is_none()
        && args.get("samples").is_none()
    {
        let (total, entries) = TextureEditor::entry_page(source, offset, limit)?;
        return text_content(&json!({"total":total,"entries":entries,"next_offset":next(total)}));
    }
    let mut report = json!({"entry":entry});
    let image = if container(source) && (stack.is_some() || name == "inspect_texture") {
        let editor = open(source, entry, stack)?;
        if name == "inspect_texture" {
            let layers = editor.layers();
            report["descriptor"] = json!(editor.entry_info(entry)?);
            report["channel_hint"] = json!(editor.channel_hint());
            report["total"] = json!(layers.len());
            report["next_offset"] = json!(next(layers.len()));
            report["layers"] = layers.iter().enumerate().skip(offset).take(limit)
                .map(|(i,layer)| json!({"index":i,"name":layer.name,"op":layer.kind(),"visible":layer.visible,"opacity":layer.opacity}))
                .collect::<Vec<_>>().into();
        }
        editor.try_image()?
    } else {
        ensure!(stack.is_none(), "Layer stacks require a YTD or YDD");
        pixels(source, entry)?
    };
    if let Some(other) = compare {
        ensure!(args.get("channel").is_none(), "Use compare without channel");
        models::asset(Path::new(other), SOURCES)?;
        let other = pixels(
            Path::new(other),
            args["compare_entry"].as_u64().unwrap_or(0) as usize,
        )?;
        let (changed, map) = texture::difference(&image, &other)
            .context("Comparison requires matching image dimensions")?;
        if name == "preview_texture" {
            return preview(map, args);
        }
        report["changed_pixels"] = json!(changed);
    }
    if name == "preview_texture" {
        return preview(image, args);
    }
    report["dimensions"] = json!(image.dimensions());
    report["has_alpha"] = json!(image.pixels().any(|p| p[3] != 255));
    if let Some(samples) = args.get("samples") {
        let points: Vec<[u32; 2]> = serde::Deserialize::deserialize(samples)?;
        let values = points
            .into_iter()
            .map(|[x, y]| {
                image
                    .get_pixel_checked(x, y)
                    .map(|p| p.0)
                    .with_context(|| format!("Sample [{x},{y}] out of range"))
            })
            .collect::<Result<Vec<_>>>()?;
        report["rgba"] = json!(values);
    }
    text_content(&report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(name: &str, args: Value) -> Result<Value> {
        let content = super::super::call(&json!({"name":name,"arguments":args}))?;
        if content["type"] == "image" {
            return Ok(content);
        }
        Ok(serde_json::from_str(content["text"].as_str().unwrap())?)
    }

    fn png(args: Value) -> Result<RgbaImage> {
        let image = run("preview_texture", args)?;
        assert_eq!(image["mimeType"], "image/png");
        let bytes = STANDARD.decode(image["data"].as_str().unwrap())?;
        Ok(image::load_from_memory(&bytes)?.into_rgba8())
    }

    #[test]
    fn stack_round_trip_compare_flatten_and_export() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let input = dir.path().join("red.png");
        let source = dir.path().join("test.ytd");
        let stack = dir.path().join("paint.vclayers");
        let flat = dir.path().join("result.ytd");
        let saved = dir.path().join("result.png");
        let dds = dir.path().join("result.dds");
        RgbaImage::from_pixel(16, 16, image::Rgba([255, 0, 0, 255])).save(&input)?;
        run(
            "edit_texture",
            json!({"source":input,"destination":source,"texture_name":"cloth_diff"}),
        )?;
        let original = std::fs::read(&source)?;
        let catalog = run("inspect_texture", json!({"source":source}))?;
        assert_eq!(catalog["entries"][0]["name"], "cloth_diff");
        assert_eq!(catalog["entries"][0]["format"], "DXT5");
        assert_eq!(catalog["entries"][0]["mipmaps"], 5);
        let edits = json!({"source":source,"destination":stack,"operations":[
            {"op":"replace","path":input},
            {"op":"paint","points":[[0,0],[0.25,0]],"radius":0,"rgba":[0,0,255,255]},
            {"op":"set","layer":1,"name":"stripe","opacity":255,"visible":true},
            {"op":"restore","points":[[0,0]],"radius":0},
            {"op":"move","layer":0,"to":2},
            {"op":"remove","layer":2},
            {"op":"undo"},{"op":"redo"}
        ]});
        assert_eq!(run("edit_texture", edits.clone())?["layers"], 2);
        assert!(run("edit_texture", edits).is_err());
        let data = run(
            "inspect_texture",
            json!({"source":source,"stack":stack,"samples":[[0,0],[2,0]],"compare":source,"limit":1}),
        )?;
        assert_eq!(data["rgba"], json!([[255, 0, 0, 255], [0, 0, 255, 255]]));
        assert_eq!(data["changed_pixels"], 4);
        assert_eq!(data["next_offset"], 1);
        assert_eq!(data["layers"][0]["name"], "stripe");
        assert_eq!(data["layers"][0]["op"], "paint");
        let diff = png(json!({"source":source,"stack":stack,"compare":source}))?;
        assert_eq!(diff[(0, 0)][0], 0);
        assert_eq!(diff[(2, 0)][0], 255);
        run(
            "edit_texture",
            json!({"source":source,"stack":stack,"destination":saved}),
        )?;
        let image = png(json!({"source":saved,"channel":"blue"}))?;
        assert_eq!(image[(2, 0)].0, [255; 4]);
        assert_eq!(
            png(json!({"source":saved,"channel":"alpha","size":4}))?.dimensions(),
            (4, 4)
        );
        run(
            "edit_texture",
            json!({"source":source,"stack":stack,"destination":flat,"operations":[{"op":"half"}]}),
        )?;
        assert_eq!(TextureEditor::open(&flat)?.dimensions(), (8, 8));
        assert_eq!(
            run("edit_texture", json!({"source":flat,"destination":dds}))?["mipmaps"],
            4
        );
        assert_eq!(png(json!({"source":dds}))?.dimensions(), (8, 8));
        assert_eq!(std::fs::read(&source)?, original);
        Ok(())
    }

    #[test]
    fn page_embedded_entries_and_preserve_neighbors() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("base.ydd");
        let copy = dir.path().join("copy.ydd");
        texture::dictionary_fixture(&source, true, *b"DXT1", 4, 96)?;
        let first = run("inspect_texture", json!({"source":source,"limit":1}))?;
        assert_eq!(first["total"], 2);
        assert_eq!(first["next_offset"], 1);
        let second = run("inspect_texture", json!({"source":source,"offset":1}))?;
        assert_eq!(second["entries"][0]["index"], 1);
        assert!(second["next_offset"].is_null());
        run(
            "edit_texture",
            json!({"source":source,"entry":1,"destination":copy,
            "operations":[{"op":"paint","points":[[0.5,0.5]],"radius":8,"rgba":[255,0,0,255]}]}),
        )?;
        for entry in [0, 1] {
            let data = run(
                "inspect_texture",
                json!({"source":source,"entry":entry,"compare":copy,"compare_entry":entry}),
            )?;
            assert_eq!(data["changed_pixels"] == 0, entry == 0);
        }
        Ok(())
    }

    #[test]
    fn set_is_one_undo_step_and_cannot_silently_skip_an_edit() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("base.ytd");
        texture::dictionary_fixture(&source, false, *b"DXT1", 4, 96)?;
        let stack = dir.path().join("edits.vclayers");
        let paint = json!({"op":"paint","points":[[0.5,0.5]],"radius":4,"rgba":[0,255,0,255]});
        let update = json!({"op":"set","layer":0,"name":"green","visible":false,"opacity":99});
        let mut args =
            json!({"source":source,"destination":stack,"operations":[paint,update,update]});
        assert!(run("edit_texture", args.clone()).is_err());
        assert!(!stack.exists());
        args["operations"][2] = json!({"op":"undo"});
        run("edit_texture", args.clone())?;
        let inspect = |stack: &Path| -> Result<Value> {
            let report = run("inspect_texture", json!({"source":source,"stack":stack}))?;
            Ok(report["layers"][0].clone())
        };
        let layer = inspect(&stack)?;
        assert_eq!(layer["name"], "Brush stroke");
        assert_eq!(layer["visible"], true);
        assert_eq!(layer["opacity"], 255);
        let redone = dir.path().join("redone.vclayers");
        args["destination"] = json!(redone);
        args["operations"]
            .as_array_mut()
            .unwrap()
            .push(json!({"op":"redo"}));
        run("edit_texture", args)?;
        let layer = inspect(&redone)?;
        assert_eq!(layer["name"], "green");
        assert_eq!(layer["visible"], false);
        assert_eq!(layer["opacity"], 99);
        Ok(())
    }

    #[test]
    fn invalid_edits_never_publish_and_cancelled_edits_preserve_source() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("base.ytd");
        texture::dictionary_fixture(&source, false, *b"DXT1", 4, 96)?;
        let original = std::fs::read(&source)?;
        let destination = dir.path().join("result.ytd");
        for op in [
            json!({"op":"paint","radius":1,"points":[[0,0]]}),
            json!({"op":"half","path":"irrelevant"}),
            json!({"op":"set","layer":0}),
            json!({"op":"remove","layer":100}),
            json!({"op":"restore","points":[],"radius":1}),
            json!({"op":"restore","points":[[0,0]],"radius":4097}),
            json!({"op":"set","layer":0,"opacity":150}),
            json!({"op":"redo"}),
            json!({"op":"move","layer":0,"to":0}),
            json!({"op":"replace","path":source}),
        ] {
            assert!(
                run(
                    "edit_texture",
                    json!({"source":source,"destination":destination,
                "operations":[{"op":"half"},op]})
                )
                .is_err(),
                "{op}"
            );
            assert!(!destination.exists());
        }
        assert!(
            run(
                "inspect_texture",
                json!({"source":source,"samples":[[9,0]]})
            )
            .is_err()
        );
        assert!(
            run(
                "inspect_texture",
                json!({"source":source,"compare_entry":1})
            )
            .is_err()
        );
        assert!(run("preview_texture", json!({"source":source,"entry":2})).is_err());
        assert!(run("preview_texture", json!({"source":source,"size":0})).is_err());
        assert!(run("preview_texture", json!({"source":source,"size":2049})).is_err());
        assert!(
            run(
                "edit_texture",
                json!({"source":source,"destination":source})
            )
            .is_err()
        );
        assert!(run("edit_texture",json!({"source":source,"destination":destination.with_extension("dds"),"operations":[{"op":"half"}]})).is_err());
        let token = crate::progress::Cancellation::default();
        token.cancel();
        let result = crate::progress::with_cancellation(Some(token), || {
            run(
                "edit_texture",
                json!({"source":source,"destination":destination}),
            )
        });
        assert!(result.is_err());
        assert_eq!(std::fs::read_dir(dir.path())?.count(), 1);
        assert_eq!(std::fs::read(&source)?, original);
        Ok(())
    }
}
