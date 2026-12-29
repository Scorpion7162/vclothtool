use super::*;
use crate::preview::{ViewportCamera, Visibility, lighting::LightingPreset};
use crate::project::SavedCamera;

mod motion;
#[cfg(test)]
mod tests;
pub(super) use motion::{apply_motion, motion_schema};

pub(super) fn scene_schema() -> Value {
    let mut scene = outfit::schema();
    let fields = scene.as_object_mut().unwrap();
    fields.remove("project");
    fields.remove("destination");
    json!({"project":{"type":"string","minLength":1},
        "outfit":{"type":"string","minLength":1,"description":"Local .voutfit instead of scene."},
        "available_only":{"type":"boolean","description":"Skip missing saved layers."},
        "scene":{"type":"object","properties":scene,"required":["item"],"additionalProperties":false,
            "description":"Inline save_outfit settings instead of a saved outfit."}})
}

pub(super) fn tools() -> Vec<Value> {
    let path = json!({"type":"string","minLength":1});
    let index = json!({"type":"integer","minimum":0});
    let edge = json!({"type":"integer","minimum":128,"maximum":2048,"default":512});
    let flag = json!({"type":"boolean"});
    let slot = json!({"type":"integer","minimum":1,"maximum":3});
    let outfit_fields = outfit::schema();
    let mut controls = json!({
        "yaw":{"type":"number","minimum":-std::f64::consts::TAU,"maximum":std::f64::consts::TAU},
        "pitch":{"type":"number","minimum":-1.57,"maximum":1.57},
        "zoom":{"type":"number","minimum":0.1,"maximum":8},
        "camera_slot":slot,"motion":motion_schema(),"solo_section":index,"hide_section":index
    });
    for key in [
        "pan",
        "render_mode",
        "lighting",
        "hour",
        "skin_highlights",
        "wire",
        "skeleton",
        "flat_maps",
        "highlight_missing",
        "panorama",
    ] {
        controls[key] = outfit_fields[key].clone();
    }
    let mut tools = Vec::from(motion::tools());
    tools.push(tool("set_camera","Save or clear project camera_slot 1–3 in a new managed revision. Use camera=[yaw,pitch,zoom] (radians), optional pan and garment_focus, or clear=true.",false,
        json!({"project":path,"destination":path,"camera_slot":slot,"camera":outfit_fields["camera"],"pan":outfit_fields["pan"],"garment_focus":flag,"clear":flag}),
        &["project","destination","camera_slot"]));
    tools.push(tool("inspect_outfit","Resolve garment indices, body names, camera, lighting and hidden layers from a saved .voutfit. Use available_only to report unresolved pieces.",true,
        json!({"project":path,"outfit":path,"available_only":flag}),&["project","outfit"]));
    for (name, description, is_scene, turntable) in [
        (
            "preview_item",
            "Render a project item or loose model as PNG. Use camera_slot or explicit yaw/pitch (radians), zoom and pan. Indices start at zero.",
            false,
            false,
        ),
        (
            "pick_viewport",
            "Pick a mesh in a preview_item or preview_outfit view at [x,y] fractions from top left. Returns section, triangle, vertices, barycentric weights and UV, or hit=null.",
            false,
            false,
        ),
        (
            "export_turntable",
            "Export a 60-frame 512×512 GIF to a new file. Use variation for the texture index. Motion holds one pose while the camera orbits.",
            false,
            true,
        ),
        (
            "preview_outfit",
            "Render a saved outfit or inline scene as square PNG. Top-level camera and appearance fields override the scene for this render.",
            true,
            false,
        ),
        (
            "export_outfit_turntable",
            "Export an outfit or inline scene as a 60-frame 512×512 GIF to a new file. Motion holds one pose while the camera orbits.",
            true,
            true,
        ),
    ] {
        let mut required = Vec::new();
        let mut fields = json!({});
        if is_scene || name == "pick_viewport" {
            if is_scene {
                required.push("project");
            }
            let mut scene = scene_schema();
            for key in [
                "only_active",
                "hide_default_ped",
                "bulk_only",
                "preview_rules",
                "reduce_clipping",
                "heel",
                "hair",
                "tint",
            ] {
                scene[key] = outfit_fields[key].clone();
            }
            scene["garment_focus"] = flag.clone();
            if !turntable {
                scene["size"] = edge.clone();
            }
            fields = scene;
        }
        if !is_scene {
            let mut model = models::source_schema();
            model["makeup"] =
                json!({"type":"string","minLength":1,"description":"Local .vmakeup stack."});
            if turntable {
                model["variation"] = model.as_object_mut().unwrap().remove("texture").unwrap();
            } else {
                model["width"] = edge.clone();
                model["height"] = edge.clone();
            }
            fields
                .as_object_mut()
                .unwrap()
                .extend(model.as_object().unwrap().clone());
        }
        fields
            .as_object_mut()
            .unwrap()
            .extend(controls.as_object().unwrap().clone());
        if name == "pick_viewport" {
            required.push("point");
            fields["point"] = json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","minimum":0,"exclusiveMaximum":1}});
        } else {
            fields["background"] =
                json!({"type":"string","enum":["studio","gray","white","black"]});
            fields["transparent"] = json!({"type":"boolean","default":name=="preview_item"});
        }
        if turntable {
            required.push("destination");
            fields["destination"] = path.clone();
        }
        let mut definition = tool(name, description, !turntable, fields, &required);
        definition["inputSchema"]["oneOf"] = if is_scene {
            json!([{"required":["outfit"]},{"required":["scene"]}])
        } else if name == "pick_viewport" {
            json!([{"required":["project","outfit"]},{"required":["project","scene"]},{"required":["project","item"]},{"required":["model"]}])
        } else {
            json!([{"required":["project","item"]},{"required":["model"]}])
        };
        tools.push(definition);
    }
    tools
}

fn set_camera(args: &Value) -> Result<Value> {
    let source = project_file(args["project"].as_str().context("Expected project")?)?;
    let dest = Path::new(
        args["destination"]
            .as_str()
            .context("Expected destination")?,
    );
    crate::grzy::local(dest)?;
    let mut p = project::open(&source)?;
    let slot = args["camera_slot"]
        .as_u64()
        .context("Expected camera_slot")?;
    let camera = if args["clear"] == true {
        ensure!(
            ["camera", "pan", "garment_focus"]
                .iter()
                .all(|k| args.get(*k).is_none()),
            "Use clear without camera, pan or garment_focus"
        );
        None
    } else {
        let camera = SavedCamera {
            angles_zoom: serde::Deserialize::deserialize(&args["camera"])
                .context("Expected camera=[yaw,pitch,zoom] or clear=true")?,
            pan: args
                .get("pan")
                .map(serde::Deserialize::deserialize)
                .transpose()?
                .unwrap_or_default(),
            garment_focus: args["garment_focus"].as_bool().unwrap_or(false),
        };
        camera.validate()?;
        Some(camera)
    };
    let target = match slot {
        1 => &mut p.camera,
        2..=3 => &mut p.detail_views[slot as usize - 2],
        _ => anyhow::bail!("Expected camera_slot from 1 to 3"),
    };
    ensure!(*target != camera, "Camera is unchanged");
    *target = camera;
    create_directory(dest, |stage| project::stage_revision(stage, p, &source))?;
    text_content(&json!({"project":dest.join("pack.vcloth"),"camera_slot":slot,"camera":camera}))
}

fn saved(args: &Value, items: &[pack::Item]) -> Result<(crate::outfit::Loaded, Vec<String>)> {
    let path = Path::new(args["outfit"].as_str().context("Choose outfit or scene")?);
    crate::grzy::local(path)?;
    ensure!(
        path.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("voutfit"))
            && project::store::unlinked(path)?.is_some_and(|m| m.is_file()),
        "Choose a local .voutfit file"
    );
    if args["available_only"] == true {
        crate::outfit::load_available(path, items)
    } else {
        Ok((crate::outfit::load(path, items)?, Vec::new()))
    }
}

pub(super) fn load_scene(args: &Value, items: &[pack::Item]) -> Result<crate::outfit::Loaded> {
    if let Some(scene) = args.get("scene") {
        ensure!(
            args.get("outfit").is_none() && args.get("available_only").is_none(),
            "Choose scene separately from outfit and available_only"
        );
        return Ok(crate::outfit::Loaded {
            scene: outfit::scene(scene, items)?,
            assets: None,
        });
    }
    Ok(saved(args, items)?.0)
}

fn inspect_outfit(args: &Value, items: &[pack::Item]) -> Result<Value> {
    let (loaded, missing) = saved(args, items)?;
    let scene = loaded.scene;
    let a = scene.appearance;
    let layers: Vec<_> = scene
        .selected
        .iter()
        .filter(|&&i| i != scene.index)
        .map(|i| {
            json!({
                "item":i,"texture":scene.variations.get(i),"hidden":scene.hidden_layers.contains(i)
            })
        })
        .collect();
    let bodies:Vec<_>=scene.base.iter().enumerate().map(|(i,path)|json!({
        "name":path.file_name().and_then(|name|name.to_str()),"texture_count":scene.body_textures.get(&i).map_or(0,Vec::len),
        "texture":scene.body_choices.get(&i).copied().unwrap_or(0),"hidden":scene.hidden_bodies.contains(&i)
    })).collect();
    text_content(
        &json!({"item":scene.index,"texture":scene.texture,"layers":layers,"bodies":bodies,
        "missing":missing,"alternate":scene.alt.checked_sub(1),"entry":scene.entry,"lod":scene.lod,
        "camera":scene.camera,"pan":scene.pan,"wire":scene.wire,"heel":scene.heel,"hair":scene.hair,"tint":scene.tint,
        "lighting":a.lighting.preset,"panorama":a.lighting.panorama.is_some(),"skin_highlights":a.lighting.skin_highlights,
        "render_mode":a.render_mode,"skeleton":a.skeleton,"flat_maps":a.flat_maps,"highlight_missing":a.highlight_missing,
        "floor":a.floor,"pinned_floor":a.pinned_floor,"only_active":a.only_active,"hide_default_ped":a.hide_default_ped,
        "preview_rules":a.preview_rules,"reduce_clipping":a.reduce_clipping,"bulk_only":a.bulk_only}),
    )
}

fn camera(
    args: &Value,
    project: Option<&project::Project>,
    mut saved: SavedCamera,
) -> Result<SavedCamera> {
    if args.get("camera_slot").is_some() {
        ensure!(
            args.get("pan").is_none(),
            "Use a saved camera or pan separately"
        );
        saved = render_camera(project.context("camera_slot needs a project")?, args)?;
    } else {
        for (index, key) in ["yaw", "pitch", "zoom"].iter().enumerate() {
            if let Some(value) = args.get(*key) {
                saved.angles_zoom[index] = serde::Deserialize::deserialize(value)?;
            }
        }
        if let Some(pan) = args.get("pan") {
            saved.pan = serde::Deserialize::deserialize(pan)?;
        }
    }
    if let Some(focus) = args["garment_focus"].as_bool() {
        saved.garment_focus = focus;
    }
    saved.validate()?;
    Ok(saved)
}

fn style(view: &mut Preview, args: &Value, female: bool) -> Result<()> {
    if let Some(mode) = args.get("render_mode") {
        view.mode = serde::Deserialize::deserialize(mode)?;
    }
    if let Some(hour) = args["hour"].as_u64() {
        ensure!(
            args.get("lighting").is_none() && hour < 24,
            "Choose one lighting preset or an hour from 0 to 23"
        );
        view.lighting.preset = LightingPreset::Hour(hour as u8);
    } else if let Some(preset) = args.get("lighting") {
        view.lighting.preset = serde::Deserialize::deserialize(preset)?;
    }
    if let Some(file) = args["panorama"].as_str() {
        view.lighting.panorama = Some(outfit::panorama(Path::new(file))?);
    }
    if let Some(skin) = args.get("skin_highlights") {
        view.lighting.skin_highlights = serde::Deserialize::deserialize(skin)?;
    }
    if let Some(flat) = args["flat_maps"].as_bool() {
        view.material_maps_enabled = !flat;
    }
    if let Some(highlight) = args["highlight_missing"].as_bool() {
        view.highlight_missing = highlight;
    }
    if let Some(wire) = args["wire"].as_bool() {
        view.wireframe = wire;
    }
    if let Some(skeleton) = args["skeleton"].as_bool() {
        view.show_skeleton = skeleton;
    }
    ensure!(
        args.get("solo_section").is_none() || args.get("hide_section").is_none(),
        "Choose solo_section or hide_section"
    );
    for (key, mode) in [
        ("solo_section", Visibility::Solo),
        ("hide_section", Visibility::Toggle),
    ] {
        if let Some(section) = args[key].as_u64() {
            ensure!(
                (section as usize) < view.section_count(),
                "Mesh section out of range"
            );
            view.selected_section = section as usize;
            view.visibility(mode);
        }
    }
    if let Some(motion) = args.get("motion") {
        apply_motion(view, motion, female)?;
    }
    Ok(())
}

pub(super) fn call(name: &str, args: &Value) -> Result<Value> {
    let picking_scene =
        name == "pick_viewport" && (args.get("outfit").is_some() || args.get("scene").is_some());
    if name == "pick_viewport" {
        let preview = if picking_scene {
            "preview_outfit"
        } else {
            "preview_item"
        };
        let fields = &lookup(preview)?.0["inputSchema"]["properties"];
        for key in args.as_object().context("Expected arguments")?.keys() {
            ensure!(
                key == "point" || fields.get(key).is_some(),
                "{key} does not apply to {preview}"
            );
        }
    }
    let (mut view, saved, female) = match name {
        "list_animations" => return motion::list(args),
        "save_motion" => return motion::save(args),
        "export_facial_mapping" => return motion::template(args),
        "set_camera" => return set_camera(args),
        _ if picking_scene
            || matches!(
                name,
                "preview_outfit" | "export_outfit_turntable" | "inspect_outfit"
            ) =>
        {
            let project = project::open(&project_file(
                args["project"].as_str().context("Expected project")?,
            )?)?;
            if name == "inspect_outfit" {
                return inspect_outfit(args, &project.items);
            }
            let mut loaded = load_scene(args, &project.items)?;
            let scene = &mut loaded.scene;
            let female = project.items[scene.index].gender == "female";
            let saved = camera(
                args,
                Some(&project),
                SavedCamera {
                    angles_zoom: scene.camera,
                    pan: scene.pan,
                    garment_focus: false,
                },
            )?;
            scene.camera = saved.angles_zoom;
            scene.pan = saved.pan;
            for (key, target) in [
                ("only_active", &mut scene.appearance.only_active),
                ("hide_default_ped", &mut scene.appearance.hide_default_ped),
                ("bulk_only", &mut scene.appearance.bulk_only),
                ("preview_rules", &mut scene.appearance.preview_rules),
                ("reduce_clipping", &mut scene.appearance.reduce_clipping),
                ("heel", &mut scene.heel),
                ("hair", &mut scene.hair),
                ("tint", &mut scene.tint),
            ] {
                if let Some(value) = args[key].as_bool() {
                    *target = value;
                }
            }
            let (view, _) = crate::tools::State::compose_outfit(&project.items, loaded)?;
            (view, saved, female)
        }
        "preview_item" | "pick_viewport" | "export_turntable" => {
            let (project, model, texture) = models::resolve(args)?;
            let female = project
                .as_ref()
                .is_some_and(|p| p.items[0].gender == "female");
            let saved = camera(
                args,
                project.as_ref(),
                SavedCamera {
                    angles_zoom: DEFAULT_PREVIEW_CAMERA,
                    pan: [0.; 2],
                    garment_focus: false,
                },
            )?;
            let lod = args
                .get("lod")
                .map(serde::Deserialize::deserialize)
                .transpose()?;
            let entry = args
                .get("entry")
                .map(serde::Deserialize::deserialize)
                .transpose()?
                .unwrap_or_default();
            let mut view = models::load_view(args, &model, texture.as_deref(), lod, entry)?;
            if let Some(file) = args["makeup"].as_str() {
                layers::paint(&mut view, texture.as_deref(), entry, Path::new(file))?;
            }
            (view, saved, female)
        }
        _ => anyhow::bail!("Unknown viewport tool"),
    };
    style(&mut view, args, female)?;
    view.focus_garment(saved.garment_focus);
    let camera = ViewportCamera::new(saved.angles_zoom, saved.pan);
    let edge = |key: &str| -> Result<u32> {
        let n = args
            .get(key)
            .map_or(Some(512), Value::as_u64)
            .filter(|v| (128..=2048).contains(v))
            .with_context(|| format!("Expected {key} from 128 to 2048"))?;
        Ok(n as u32)
    };
    let size = if name == "preview_outfit" || picking_scene {
        [edge("size")?; 2]
    } else {
        [edge("width")?, edge("height")?]
    };
    if name == "pick_viewport" {
        let point: [f32; 2] = serde::Deserialize::deserialize(&args["point"])?;
        ensure!(
            point.iter().all(|v| (0.0..1.0).contains(v)),
            "Point must be inside the viewport"
        );
        let hit=view.pick_viewport_mesh(camera,size.map(|n|n as usize),point).map(|hit|{
            view.select_section(&hit);
            json!({"layer":hit.layer,"section":view.selected_section,"triangle":hit.triangle,"vertices":hit.vertices,
                "barycentric":hit.barycentric,"uv":hit.uv})
        });
        return text_content(&json!({"hit":hit}));
    }
    let transparent = args
        .get("transparent")
        .map_or(Some(name == "preview_item"), Value::as_bool)
        .context("Expected boolean transparent")?;
    if matches!(name, "export_turntable" | "export_outfit_turntable") {
        let destination = Path::new(
            args["destination"]
                .as_str()
                .context("Expected destination")?,
        );
        crate::grzy::local(destination)?;
        crate::DesktopRenderer {
            backdrop: background(args)?,
            ..Default::default()
        }
        .turntable_gif(&view, camera, transparent, destination)?;
        return text_content(
            &json!({"destination":destination,"frames":60,"width":512,"height":512}),
        );
    }
    let temp = tempfile::tempdir()?;
    let file = temp.path().join("preview.png");
    view.save_with_background(&file, camera, size, transparent, background(args)?)?;
    png_content(&file)
}
