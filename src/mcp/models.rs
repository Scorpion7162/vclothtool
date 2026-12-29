use super::*;
use crate::preview::material::Material;
use std::path::PathBuf;

pub(super) fn source_schema() -> Value {
    let index = json!({"type":"integer","minimum":0});
    let path = json!({"type":"string","minLength":1});
    json!({
        "project":path, "item":index, "alternate":index, "texture":index,
        "model":{"type":"string","minLength":1,"description":"Loose Legacy YDD or OBJ instead of project and item."},
        "texture_path":{"type":"string","minLength":1,"description":"Optional YTD, PNG or JPEG for a loose model."},
        "nearby_maps":{"type":"boolean","description":"Use Quick Look sibling YTDs for a loose YDD. Omit texture_path, entry and lod."},
        "lod":{"type":"integer","minimum":0,"maximum":3}, "entry":index
    })
}

pub(super) fn tools() -> Vec<Value> {
    let path = json!({"type":"string","minLength":1});
    let index = json!({"type":"integer","minimum":0});
    let source = source_schema();
    let with_source = |mut fields: Value| {
        fields
            .as_object_mut()
            .unwrap()
            .extend(source.as_object().unwrap().clone());
        fields
    };
    let edge = json!({"type":"integer","minimum":1,"maximum":4096,"description":"Default 2048 without overlay."});
    let mut definitions = vec![
        tool(
            "inspect_drawable",
            "Inspect a zero-based project item or loose model. Summary includes LOD, UV and rig counts. Page detail rows via offset and limit. For maps, entry selects the texture entry.",
            true,
            with_source(json!({
                "detail":{"type":"string","enum":["summary","sections","bones","shaders","vertices","triangles","uv_materials","maps"],"default":"summary"},
                "offset":index,"limit":{"type":"integer","minimum":1,"maximum":500,"description":"List details only. Default 100."}
            })),
            &[],
        ),
        tool(
            "uv_template",
            "Return UV0 edges for a project item or loose model as a transparent PNG. Overlay uses the selected texture or embedded YDD entry at native size instead of width/height.",
            true,
            with_source(json!({
                "width":edge,"height":edge,"overlay":{"type":"string","enum":["texture","embedded"]}
            })),
            &[],
        ),
        tool(
            "export_obj",
            "Export project + item, project + saved outfit, or loose model to a new folder with model.obj, model.mtl and diffuse PNGs. Geometry and UVs only, no rig.",
            false,
            with_source(json!({
                "destination":path,"outfit":path,"available_only":{"type":"boolean","description":"Skip missing garments in a saved outfit."}
            })),
            &["destination"],
        ),
        tool(
            "edit_ydd_shaders",
            "Save specular edits to a new loose Legacy YDD. Use inspect_drawable with detail=shaders for indices. For managed projects use edit_project.",
            false,
            json!({
                "model":path,"destination":path,"shaders":shader_schema()
            }),
            &["model", "destination", "shaders"],
        ),
    ];
    for definition in &mut definitions {
        if definition["name"] == "edit_ydd_shaders" {
            continue;
        }
        let mut choices = vec![
            json!({"required":["model"]}),
            json!({"required":["project","item"]}),
        ];
        if definition["name"] == "export_obj" {
            choices.push(json!({"required":["project","outfit"]}));
        }
        if definition["name"] == "uv_template" {
            definition["inputSchema"]["properties"]
                .as_object_mut()
                .unwrap()
                .remove("nearby_maps");
        }
        definition["inputSchema"]["oneOf"] = Value::Array(choices);
    }
    definitions
}

pub(super) fn asset(path: &Path, allowed: &[&str]) -> Result<()> {
    crate::grzy::local(path)?;
    ensure!(
        path.extension()
            .is_some_and(|ext| allowed.iter().any(|e| ext.eq_ignore_ascii_case(e)))
            && project::store::unlinked(path)?.is_some_and(|m| m.is_file()),
        "Choose a local {} file: {}",
        allowed.join("/"),
        path.display()
    );
    Ok(())
}

pub(super) fn resolve(
    args: &Value,
) -> Result<(Option<project::Project>, PathBuf, Option<PathBuf>)> {
    if let Some(model) = args.get("model") {
        ensure!(
            ["project", "item", "alternate", "texture", "variation"]
                .iter()
                .all(|k| args.get(k).is_none()),
            "Use model plus optional texture_path, or project and item"
        );
        let model = Path::new(model.as_str().context("Expected a model path")?);
        asset(model, &["ydd", "obj"])?;
        let texture: Option<PathBuf> = args
            .get("texture_path")
            .map(serde::Deserialize::deserialize)
            .transpose()?;
        if let Some(path) = &texture {
            asset(path, &["ytd", "png", "jpg", "jpeg"])?;
        }
        return Ok((None, model.to_owned(), texture));
    }
    ensure!(
        args.get("texture_path").is_none(),
        "texture_path requires model"
    );
    let file = project_file(
        args["project"]
            .as_str()
            .context("Supply project and item, or model")?,
    )?;
    let index: usize =
        serde::Deserialize::deserialize(&args["item"]).context("Expected nonnegative item")?;
    let p = project::open_single_item(&file, index)?;
    let item = &p.items[0];
    ensure!(
        args.get("texture").is_none() || args.get("variation").is_none(),
        "Choose one of texture or variation"
    );
    let texture = if let Some(value) = args.get("texture").or_else(|| args.get("variation")) {
        let index: usize = serde::Deserialize::deserialize(value)?;
        Some(
            item.textures
                .get(index)
                .context(if args.get("variation").is_some() {
                    "Variation out of range"
                } else {
                    "Texture out of range"
                })?,
        )
    } else {
        item.preview_texture()
    }
    .map(PathBuf::from);
    let model = render_model(item, args)?.to_owned();
    Ok((Some(p), model, texture))
}

pub(super) fn shader_schema() -> Value {
    let value = json!({"type":"number","minimum":0,"exclusiveMaximum":1e12});
    json!({"description":"Set Legacy YDD specular values by zero-based shader index. Omitted fields retain their values.","type":"array","minItems":1,"maxItems":512,"items":{"type":"object","additionalProperties":false,"required":["index"],"minProperties":2,"properties":{"index":{"type":"integer","minimum":0},"intensity":value,"falloff":value}}})
}

pub(super) fn load_view(
    args: &Value,
    model: &Path,
    texture: Option<&Path>,
    lod: Option<usize>,
    entry: usize,
) -> Result<Preview> {
    if args["nearby_maps"] == true {
        ensure!(
            args.get("model").is_some()
                && model
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("ydd"))
                && texture.is_none()
                && lod.is_none()
                && args.get("entry").is_none(),
            "nearby_maps requires a loose YDD without texture_path, entry or lod"
        );
        return Ok(Preview::quick_model(model)?.0);
    }
    Preview::load_at(model, texture, lod, entry)
}

pub(super) fn edited_shaders(source: &Path, edits: Vec<ShaderEdit>) -> Result<Material> {
    ensure!(
        (1..=512).contains(&edits.len()),
        "Supply 1 to 512 shader edits"
    );
    let mut material = Material::open(source)?;
    let mut seen = std::collections::BTreeSet::new();
    for edit in edits {
        ensure!(seen.insert(edit.index), "Duplicate shader index");
        ensure!(
            edit.intensity.is_some() || edit.falloff.is_some(),
            "Specify intensity or falloff"
        );
        let pair = material
            .values
            .get_mut(edit.index)
            .context("Shader index out of range")?;
        if let Some(v) = edit.intensity {
            pair[0] = v;
        }
        if let Some(v) = edit.falloff {
            pair[1] = v;
        }
    }
    Ok(material)
}

fn detail_page(args: &Value, total: usize, rows: impl Iterator<Item = Value>) -> Result<Value> {
    let (offset, limit) = page_args(args, 100, 500)?;
    let offset = offset.min(total as u64) as usize;
    let rows: Vec<_> = rows.skip(offset).take(limit as usize).collect();
    let next = offset + rows.len();
    text_content(
        &json!({"detail":args["detail"],"total":total,"offset":offset,
        "next_offset":(next<total).then_some(next),"rows":rows}),
    )
}

fn inspect(
    args: &Value,
    view: &Preview,
    model: &Path,
    texture: Option<&Path>,
    p: Option<&project::Project>,
) -> Result<Value> {
    let detail = args["detail"].as_str().unwrap_or("summary");
    match detail {
        "sections" => {
            let rows = view.mesh_sections().enumerate().map(
                |(index, (drawable, shader, slot, first, count))| {
                    json!({"index":index,"drawable":drawable,"shader":shader,"shader_index":slot,
                       "first_triangle":first,"triangles":count})
                },
            );
            detail_page(args, view.section_count(), rows)
        }
        "bones" => {
            let rows = view
                .bone_tags()
                .enumerate()
                .map(|(index, (tag, name))| json!({"index":index,"tag":tag,"name":name}));
            detail_page(args, view.bone_tags().count(), rows)
        }
        "vertices" => {
            let rows = view.mesh_vertices().enumerate().map(|(index, (position,normal,uv))| {
                json!({"index":index,"position":position,"normal":normal,"uv":uv})
            });
            detail_page(args, rows.len(), rows)
        }
        "triangles" => {
            let rows = view
                .mesh_triangles()
                .iter()
                .enumerate()
                .map(|(index, vertices)| json!({"index":index,"vertices":vertices}));
            detail_page(args, rows.len(), rows)
        }
        "uv_materials" => {
            let materials = view.uv_materials();
            let rows = materials
                .iter()
                .map(|m| json!({"layer":m.layer,"drawable":m.drawable,"shader":m.shader}));
            detail_page(args, rows.len(), rows)
        }
        "maps" => {
            let [diffuse, normal, specular] = view.material_map_counts();
            text_content(
                &json!({"diffuse":diffuse,"normal":normal,"specular":specular,
                "fallback_entry":view.fallback_texture_entry(),"missing":view.missing_maps()}),
            )
        }
        "summary" => {
            let rig = view.rig_stats();
            let entries = texture
                .filter(|path| {
                    path.extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("ytd"))
                })
                .map(crate::texture::TextureEditor::entries)
                .transpose()?
                .unwrap_or_default();
            let embedded = model
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("ydd"))
                .then(|| crate::texture::TextureEditor::entries(model).ok())
                .flatten();
            let texture_labels: Vec<_> = p
                .into_iter()
                .flat_map(|p| {
                    let item = &p.items[0];
                    (0..item.textures.len()).map(move |index| item.texture_label(index))
                })
                .collect();
            let m = view.mesh_stats();
            let levels = if model
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("obj"))
            {
                vec![crate::preview::LodStats {
                    level: 0,
                    vertices: m.vertices,
                    triangles: m.triangles,
                }]
            } else {
                Preview::lod_stats(model)?
            };
            text_content(&json!({
                "lods":levels.iter().map(|s| s.level).collect::<Vec<_>>(),"lod_stats":levels,
                "entries":entries,"embedded":embedded,"texture_labels":texture_labels,
                "vertices":m.vertices,"triangles":m.triangles,"bounds":m.bounds,"uvBounds":m.uv_bounds,
                "missingUV":m.missing_uv_triangles,"collapsedUV":m.degenerate_uv_triangles,"outsideUV":m.out_of_bounds_uv_triangles,
                "sections":view.section_count(),"editable_shaders":view.shine_values.len(),
                "rig":{"bones":rig.bones,"weighted_vertices":rig.weighted_vertices,"posed_vertices":rig.posed_vertices}
            }))
        }
        _ => anyhow::bail!("Unknown drawable detail"),
    }
}

fn uv(
    args: &Value,
    view: &Preview,
    model: &Path,
    texture: Option<&Path>,
    entry: usize,
) -> Result<Value> {
    let tmp = tempfile::tempdir()?;
    let file = tmp.path().join("uv.png");
    if let Some(overlay) = args.get("overlay") {
        ensure!(
            args.get("width").is_none() && args.get("height").is_none(),
            "Overlay uses native texture dimensions"
        );
        let source = match overlay.as_str() {
            Some("texture") => texture.context("Overlay requires a texture")?,
            Some("embedded") => {
                ensure!(
                    model
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("ydd")),
                    "Embedded textures require a YDD"
                );
                model
            }
            _ => anyhow::bail!("Choose texture or embedded overlay"),
        };
        let mut image = Preview::uv_texture(source, entry)?;
        view.uv_overlay(&mut image)?;
        image.save(&file)?;
    } else {
        ensure!(args.get("entry").is_none(), "entry requires overlay");
        let edge = |key: &str| -> Result<u32> {
            Ok(args
                .get(key)
                .map(serde::Deserialize::deserialize)
                .transpose()?
                .unwrap_or(2048))
        };
        view.save_uv_template(&file, edge("width")?, edge("height")?)?;
    }
    png_content(&file)
}

fn export(view: &Preview, args: &Value) -> Result<Value> {
    let target = Path::new(
        args["destination"]
            .as_str()
            .context("Choose a new directory")?,
    );
    crate::grzy::local(target)?;
    let mut files = Vec::new();
    create_directory(target, |stage| {
        view.export_obj(&stage.join("model.obj"))?;
        for entry in std::fs::read_dir(stage)? {
            files.push(entry?.file_name().to_string_lossy().into_owned());
        }
        crate::progress::checkpoint()
    })?;
    files.sort_unstable();
    text_content(&json!({"destination":target,"model":target.join("model.obj"),"files":files}))
}

pub(super) fn call(name: &str, args: &Value) -> Result<Value> {
    if name == "edit_ydd_shaders" {
        let model = Path::new(args["model"].as_str().context("Expected a model path")?);
        asset(model, &["ydd"])?;
        let destination = Path::new(
            args["destination"]
                .as_str()
                .context("Choose a new YDD path")?,
        );
        crate::grzy::local(destination)?;
        let edits: Vec<ShaderEdit> = serde::Deserialize::deserialize(&args["shaders"])?;
        let count = edits.len();
        let material = edited_shaders(model, edits)?;
        create_file(destination, |path| material.save(path))?;
        return text_content(&json!({"destination":destination,"edited":count}));
    }
    if args.get("outfit").is_some() {
        ensure!(
            name == "export_obj"
                && [
                    "item",
                    "texture",
                    "alternate",
                    "model",
                    "texture_path",
                    "entry",
                    "lod",
                    "nearby_maps"
                ]
                .iter()
                .all(|k| args.get(k).is_none()),
            "Supply project and outfit without model or item options"
        );
        let file = project_file(
            args["project"]
                .as_str()
                .context("outfit requires project")?,
        )?;
        let p = project::open(&file)?;
        let (view, _) =
            crate::tools::State::compose_outfit(&p.items, viewport::load_scene(args, &p.items)?)?;
        return export(&view, args);
    }
    ensure!(
        args.get("available_only").is_none(),
        "available_only requires outfit"
    );
    let (project, model, texture) = resolve(args)?;
    let lod = args
        .get("lod")
        .map(serde::Deserialize::deserialize)
        .transpose()?;
    let entry = args
        .get("entry")
        .map(serde::Deserialize::deserialize)
        .transpose()?
        .unwrap_or(0);
    let maps = args["detail"] == "maps";
    if name == "inspect_drawable" {
        ensure!(
            maps || (args.get("entry").is_none() && args["nearby_maps"] != true),
            "entry and nearby_maps require detail=maps"
        );
        ensure!(
            (args.get("detail").is_some() && args["detail"] != "summary" && !maps)
                || (args.get("offset").is_none() && args.get("limit").is_none()),
            "Paging requires a list detail"
        );
        if args["detail"] == "shaders" {
            ensure!(lod.is_none(), "Shader indices span all LODs");
            let material = Material::open(&model)?;
            return detail_page(args,material.values.len(),material.values.iter().enumerate().map(
                |(index,[intensity,falloff])|json!({"index":index,"intensity":intensity,"falloff":falloff})
            ));
        }
    }
    let texture = texture.as_deref();
    if name == "uv_template" && args["overlay"] != "texture" {
        ensure!(
            args.get("texture").is_none() && args.get("texture_path").is_none(),
            "Texture selection requires overlay=texture"
        );
    }
    let view = if name == "export_obj" || maps {
        load_view(args, &model, texture, lod, entry)?
    } else {
        Preview::load_at(&model, None, lod, 0)?
    };
    match name {
        "inspect_drawable" => inspect(args, &view, &model, texture, project.as_ref()),
        "uv_template" => uv(args, &view, &model, texture, entry),
        "export_obj" => export(&view, args),
        _ => anyhow::bail!("Unknown model tool"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn invoke(name: &str, args: Value) -> Result<Value> {
        let result = super::super::call(&json!({"name":name,"arguments":args}))?;
        if result["type"] == "image" {
            let bytes = STANDARD.decode(result["data"].as_str().unwrap())?;
            let png = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)?;
            return Ok(json!([png.width(), png.height()]));
        }
        Ok(serde_json::from_str(result["text"].as_str().unwrap())?)
    }

    #[test]
    fn obj_details_uv_and_material_round_trip() -> Result<()> {
        let root = tempfile::tempdir()?;
        let model = root.path().join("mesh.obj");
        let texture = root.path().join("diffuse.png");
        let destination = root.path().join("output");
        fs::write(
            &model,
            "v 0 0 0\nv 1 0 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 0 1\nf 1/1 2/2 3/3",
        )?;
        image::RgbaImage::from_pixel(32, 16, image::Rgba([255, 0, 0, 255])).save(&texture)?;
        let inspect = |args: Value| invoke("inspect_drawable", args);
        let report = inspect(json!({"model":model}))?;
        assert_eq!(report["vertices"], 3);
        assert_eq!(report["collapsedUV"], 0);
        assert_eq!(report["lods"], json!([0]));
        for detail in ["sections", "triangles", "bones", "uv_materials", "maps"] {
            let page = inspect(json!({"model":model,"detail":detail}))?;
            match detail {
                "sections" => assert_eq!(page["rows"][0]["triangles"], 1),
                "triangles" => assert_eq!(page["rows"][0]["vertices"], json!([0, 1, 2])),
                "maps" => assert_eq!(page["missing"], json!([])),
                _ => assert_eq!(page["total"], 0),
            }
        }
        let page = inspect(json!({"model":model,"detail":"vertices","limit":1,"offset":1}))?;
        assert_eq!(page["rows"][0]["position"], json!([1.0, 0.0, 0.0]));
        assert_eq!(page["next_offset"], 2);
        let end = inspect(json!({"model":model,"detail":"vertices","offset":u64::MAX}))?;
        assert_eq!(end["rows"], json!([]));
        assert_eq!(end["next_offset"], Value::Null);
        assert_eq!(
            invoke("uv_template", json!({"model":model,"width":96,"height":64}))?,
            json!([96, 64])
        );
        assert_eq!(
            invoke(
                "uv_template",
                json!({"model":model,"overlay":"texture","texture_path":texture})
            )?,
            json!([32, 16])
        );
        let ytd = root.path().join("test.ytd");
        assert_eq!(
            inspect(json!({"model":model,"detail":"maps","texture_path":texture}))?["fallback_entry"],
            0
        );
        crate::texture::dictionary_fixture(&ytd, false, *b"DXT1", 4, 96)?;
        let dimensions = crate::texture::comparison_image(&ytd, 1)?.dimensions();
        assert_eq!(
            invoke(
                "uv_template",
                json!({"model":model,"overlay":"texture","texture_path":ytd,"entry":1})
            )?,
            json!(dimensions)
        );
        assert_eq!(
            inspect(json!({"model":model,"texture_path":ytd}))?["entries"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        let args = json!({"model":model,"destination":destination,"texture_path":texture});
        let cancel = crate::progress::Cancellation::default();
        cancel.cancel();
        let view = Preview::load(&model, None)?;
        assert!(crate::progress::with_cancellation(Some(cancel), || export(&view, &args)).is_err());
        assert!(!destination.exists());
        let out = invoke("export_obj", args.clone())?;
        assert_eq!(
            out["files"],
            json!(["model.mtl", "model.obj", "model_0.png"])
        );
        assert_eq!(inspect(json!({"model":out["model"]}))?["triangles"], 1);
        let bytes = fs::read(destination.join("model.obj"))?;
        assert!(invoke("export_obj", args).is_err());
        assert_eq!(bytes, fs::read(destination.join("model.obj"))?);
        for args in [
            json!({"model":model,"lod":1}),
            json!({"model":model,"detail":"vertices","limit":0}),
            json!({"model":model,"offset":1}),
            json!({"model":model,"detail":"maps","entry":1}),
            json!({"model":model,"detail":"maps","nearby_maps":true}),
            json!({"model":model,"alternate":0}),
            json!({"model":model,"item":0,"project":root.path()}),
            json!({"model":texture}),
            json!({"model":model,"detail":"shaders"}),
            json!({"item":0}),
        ] {
            assert!(inspect(args).is_err());
        }
        for args in [
            json!({"model":model,"width":4097}),
            json!({"model":model,"overlay":"embedded"}),
            json!({"model":model,"overlay":"texture","width":32,"texture_path":texture}),
            json!({"model":model,"overlay":"texture"}),
            json!({"model":model,"texture_path":texture}),
            json!({"model":model,"entry":1}),
        ] {
            assert!(invoke("uv_template", args).is_err());
        }
        Ok(())
    }

    #[test]
    fn ydd_project_alternate_and_saved_outfit_export() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let model = root.join("coat.ydd");
        let alt = root.join("alt.ydd");
        let manifest = root.join("pack.vcloth");
        let outfit = root.join("coat.voutfit");
        let ydd = |lod| {
            crate::preview::legacy_mesh::synth::build_synthetic_ydd(
                &[(
                    lod,
                    vec![[0., 0., 0.], [1., 0., 0.], [0., 0., 1.]],
                    vec![[0., 1., 0.]; 3],
                    vec![[0, 1, 2]],
                    1,
                )],
                Default::default(),
            )
        };
        fs::write(&model, ydd(0))?;
        fs::write(&alt, ydd(1))?;
        // Attach the two-entry texture fixture in unused space in the synthetic drawable.
        let embedded = root.join("embedded.ydd");
        crate::texture::dictionary_fixture(&embedded, true, *b"DXT1", 4, 96)?;
        let (dictionary, dict_header) = crate::preview::Resource::with_header(&embedded)?;
        let (mut mesh, mut header) = crate::preview::Resource::with_header(&model)?;
        let drawable = mesh.buffers().list(0x30)?[0];
        mesh.0[0x1000..0x1200].copy_from_slice(&dictionary.0[..512]);
        for (at, dest) in [
            (drawable + 0x10, 0x1090),
            (0x1098, 0x10c0),
            (0x10f0, 0x1100),
            (0x1100, 0x1110),
            (0x1108, 0x1188),
        ] {
            mesh.0[at..at + 8].copy_from_slice(&(0x5000_0000u64 | dest).to_le_bytes());
        }
        mesh.0.extend_from_slice(&dictionary.0[512..]);
        header[12..].copy_from_slice(&dict_header[12..]);
        crate::texture::write_resource(&embedded, &header, &mesh.0)?;
        assert_eq!(
            invoke(
                "uv_template",
                json!({"model":embedded,"overlay":"embedded","entry":1})
            )?,
            json!([8, 8])
        );
        let p = project::Project {
            addon: true,
            items: vec![pack::Item {
                model: model.to_string_lossy().into_owned(),
                alternates: vec![alt.to_string_lossy().into_owned()],
                slot: "jbib".into(),
                gender: "male".into(),
                suffix: "u".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        project::save(&manifest, &p)?;
        let report = invoke(
            "inspect_drawable",
            json!({"project":root,"item":0,"alternate":0,"lod":1}),
        )?;
        assert_eq!(report["lods"], json!([1]));
        assert_eq!(report["vertices"], 3);
        assert_eq!(report["collapsedUV"], 1);
        assert_eq!(
            invoke(
                "inspect_drawable",
                json!({"model":model,"detail":"maps","nearby_maps":true})
            )?["missing"],
            json!([])
        );
        assert!(
            invoke(
                "inspect_drawable",
                json!({"model":model,"detail":"maps","nearby_maps":true,"lod":0})
            )
            .is_err()
        );
        assert!(
            invoke(
                "inspect_drawable",
                json!({"project":root,"item":0,"alternate":1})
            )
            .is_err()
        );
        assert!(
            invoke(
                "inspect_drawable",
                json!({"project":root,"item":0,"texture":0})
            )
            .is_err()
        );
        assert_eq!(
            invoke(
                "uv_template",
                json!({"project":manifest,"item":0,"width":32,"height":32})
            )?,
            json!([32, 32])
        );
        invoke(
            "export_obj",
            json!({"project":manifest,"item":0,"destination":root.join("single")}),
        )?;
        invoke(
            "save_outfit",
            json!({"project":manifest,"item":0,"destination":outfit}),
        )?;
        let dest = root.join("look");
        assert!(
            invoke(
                "export_obj",
                json!({"project":root,"item":0,"outfit":outfit,"destination":dest})
            )
            .is_err()
        );
        assert!(!dest.exists());
        invoke(
            "export_obj",
            json!({"project":root,"outfit":outfit,"destination":dest}),
        )?;
        assert!(dest.join("model.obj").is_file());
        Ok(())
    }

    #[test]
    fn shader_copy_keeps_original_and_rejects_invalid_edits() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let model = dir.path().join("shader.ydd");
        let dest = dir.path().join("edited.ydd");
        // Single Legacy shader with intensity and falloff in a two-parameter block.
        let mut bytes = [0u8; 512];
        for (at, to) in [
            (0x30, 0x40),
            (0x40, 0x50),
            (0x60, 0x80),
            (0x90, 0xa0),
            (0xa0, 0xb0),
            (0xb0, 0xd0),
            (0xd8, 0xf0),
            (0xe8, 0x100),
        ] {
            bytes[at..at + 8].copy_from_slice(&(0x5000_0000u64 | to).to_le_bytes());
        }
        for at in [0x38, 0x98, 0xd0, 0xe0] {
            bytes[at] = 1;
        }
        bytes[0xc0] = 2;
        bytes[0xc4] = 64;
        bytes[0xf0..0xf4].copy_from_slice(&1f32.to_le_bytes());
        bytes[0x100..0x104].copy_from_slice(&8f32.to_le_bytes());
        bytes[0x110..0x114].copy_from_slice(&0xf418334fu32.to_le_bytes());
        bytes[0x114..0x118].copy_from_slice(&0x87744680u32.to_le_bytes());
        crate::texture::write_resource(&model, b"RSC7\xa5\0\0\0\0\0\0\x08\0\0\0\0", &bytes)?;
        let original = fs::read(&model)?;
        let edit = |shaders: Value| {
            invoke(
                "edit_ydd_shaders",
                json!({"model":model,"destination":dest,"shaders":shaders}),
            )
        };
        for bad in [
            json!([]),
            json!([{"index":0}]),
            json!([{"index":1,"falloff":1}]),
            json!([{"index":0,"intensity":-1}]),
            json!([{"index":0,"falloff":1e12}]),
            json!([{"index":0,"intensity":1},{"index":0,"falloff":1}]),
        ] {
            assert!(edit(bad).is_err());
            assert!(!dest.exists());
        }
        let changes = json!([{"index":0,"intensity":0.25}]);
        assert_eq!(edit(changes.clone())?["edited"], 1);
        let page = invoke("inspect_drawable", json!({"model":dest,"detail":"shaders"}))?;
        assert_eq!(
            page["rows"][0],
            json!({"index":0,"intensity":0.25,"falloff":8.0})
        );
        assert!(edit(changes.clone()).is_err());
        let file = dir.path().join("pack.vcloth");
        let p = project::Project {
            items: vec![pack::Item {
                model: model.to_string_lossy().into_owned(),
                slot: "jbib".into(),
                gender: "male".into(),
                suffix: "u".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        project::save(&file, &p)?;
        let revised = invoke(
            "edit_project",
            json!({
                "project":file,"item":0,"shaders":changes,"destination":dir.path().join("revision")
            }),
        )?;
        let project_values = invoke(
            "inspect_project",
            json!({"project":revised["project"],"shader_item":0}),
        )?;
        assert_eq!(project_values["shaders"], page["rows"]);
        assert_eq!(fs::read(&model)?, original);
        Ok(())
    }
}
