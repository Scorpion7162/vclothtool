use super::*;
use crate::placement::{Placement, ZoneMesh, merge_set, read_set};
use crate::tattoo::{TattooSpec, TattooZone};
use serde::Deserialize;

pub(super) fn tools() -> Vec<Value> {
    let ink = ink::schema();
    let settings = projects::settings_schema(false);
    vec![
        tool(
            "preview_tattoo",
            "Render a 512px tattoo PNG from project and zero-based tattoo, or png. Override placement without saving. Body uses project and default meshes, or an isolated mesh or mesh_folder. Supply pick instead for a surface hit.",
            true,
            json!({
                "project":ink["project"], "tattoo":ink["tattoo"], "png":ink["png"],
                "zone":ink["zone"], "female":ink["female"], "position":ink["position"], "scale":ink["scale"], "rotation":ink["rotation"],
                "view":{"type":"string","enum":["uv","body"],"description":"Defaults to uv, or body when a mesh, mesh_folder or camera is supplied."},
                "grid":{"type":"boolean","default":true},
                "camera":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"},"description":"Yaw and pitch in radians, zoom. Pitch ±1.57, zoom 0.3–6."},
                "mesh":{"type":"string","minLength":1,"description":"YDD or OBJ for this zone."},
                "mesh_folder":ink["project"],
                "pick":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","minimum":0,"maximum":1},"description":"Normalised [x,y] from top left. Returns hit, zone and position. Artwork optional."}
            }),
            &[],
        ),
        tool(
            "set_tattoo_meshes",
            "Save a managed revision with new tattoo placement meshes. Supply a mesh_folder (male/torso.obj, female_left_arm.ydd), or female, zone and mesh. Other mappings survive.",
            false,
            json!({
                "project":ink["project"], "destination":ink["destination"], "zone":ink["zone"], "female":ink["female"],
                "mesh":{"type":"string","description":"OBJ or YDD with UVs. Empty restores the default for this zone."},
                "mesh_folder":ink["project"]
            }),
            &["project", "destination"],
        ),
        tool(
            "export_tattoos",
            "Build a standalone FiveM resource from saved tattoos and badges. Omit tattoos for all, or select zero-based indices in export order. Excludes clothing and makeup. Destination must be new.",
            false,
            json!({
                "project":ink["project"], "destination":ink["destination"],
                "tattoos":{"type":"array","minItems":1,"items":ink["tattoo"],"uniqueItems":true},
                "tattoo_outputs":settings["tattoo_outputs"],"tattoos_dump":settings["tattoos_dump"],
                "inspector":{"type":"boolean","default":false,"description":"Include tattoos-info.json."}
            }),
            &["project", "destination"],
        ),
    ]
}

fn meshes(args: &Value, selected: Option<(bool, TattooZone)>) -> Result<Vec<ZoneMesh>> {
    if let Some(root) = args["mesh_folder"].as_str() {
        ensure!(args.get("mesh").is_none(), "Choose mesh or mesh_folder");
        let root = Path::new(root);
        crate::grzy::local(root)?;
        return read_set(root);
    }
    let (female, zone) = selected.context("Specify female and zone for a single mesh")?;
    let path = args["mesh"]
        .as_str()
        .context("Provide mesh or mesh_folder")?;
    models::asset(Path::new(path), &["obj", "ydd"])?;
    Ok(vec![ZoneMesh {
        female,
        zone,
        path: path.to_owned(),
    }])
}

fn set_meshes(args: &Value) -> Result<Value> {
    let file = project_file(args["project"].as_str().context("Missing project")?)?;
    let dest = Path::new(
        args["destination"]
            .as_str()
            .context("Missing destination")?,
    );
    crate::grzy::local(dest)?;
    let mut p = project::open(&file)?;
    ensure!(p.addon, "Tattoos require an add-on project");
    if args.get("mesh_folder").is_some() {
        ensure!(
            args.get("female").is_none() && args.get("zone").is_none(),
            "Folder names specify gender and zone"
        );
        p.zone_meshes = merge_set(meshes(args, None)?, &p.zone_meshes);
    } else {
        let female = args["female"]
            .as_bool()
            .context("Specify female for a single mesh")?;
        let zone =
            TattooZone::deserialize(&args["zone"]).context("Specify zone for a single mesh")?;
        if args["mesh"] == "" {
            let n = p.zone_meshes.len();
            p.zone_meshes
                .retain(|m| m.female != female || m.zone != zone);
            ensure!(n != p.zone_meshes.len(), "No custom mesh for this zone");
        } else {
            p.zone_meshes = merge_set(meshes(args, Some((female, zone)))?, &p.zone_meshes);
        }
    }
    Placement::default().load_set(&p.zone_meshes)?;
    let count = p.zone_meshes.len();
    create_directory(dest, |stage| project::stage_revision(stage, p, &file))?;
    text_content(&json!({"project":dest.join("pack.vcloth"),"zone_count":count}))
}

#[derive(Deserialize)]
struct Options {
    project: Option<String>,
    tattoo: Option<usize>,
    png: Option<String>,
    female: Option<bool>,
    zone: Option<TattooZone>,
    position: Option<[f32; 2]>,
    scale: Option<[f32; 2]>,
    rotation: Option<f32>,
    camera: Option<[f32; 3]>,
    grid: Option<bool>,
    pick: Option<[f32; 2]>,
}

fn export_tattoos(args: &Value) -> Result<Value> {
    let file = project_file(args["project"].as_str().context("Missing project")?)?;
    let dest = Path::new(
        args["destination"]
            .as_str()
            .context("Missing destination")?,
    );
    crate::grzy::local(dest)?;
    let (mut p, _, _) = project::open_page(&file, 0, 0)?;
    if let Some(indices) = args["tattoos"].as_array() {
        p.tattoos = indices
            .iter()
            .map(|id| {
                let n = usize::deserialize(id)?;
                p.tattoos
                    .get(n)
                    .cloned()
                    .with_context(|| format!("Tattoo {n} out of range"))
            })
            .collect::<Result<Vec<_>>>()?;
    }
    if let Some(outputs) = args.get("tattoo_outputs") {
        p.tattoo_outputs = crate::tattoo::Outputs::deserialize(outputs)?;
    }
    if let Some(dump) = args["tattoos_dump"].as_bool() {
        p.tattoos_dump = dump;
    }
    exports::publish_resource(dest, |output| {
        crate::publish::build_tattoos(&p, output, args["inspector"] == true)
    })?;
    text_content(&json!({"destination":dest,"tattoo_count":p.tattoos.len()}))
}

pub(super) fn call(name: &str, args: &Value) -> Result<Value> {
    if name == "set_tattoo_meshes" {
        return set_meshes(args);
    }
    if name == "export_tattoos" {
        return export_tattoos(args);
    }
    let opts = Options::deserialize(args)?;
    let custom = args.get("mesh").is_some() || args.get("mesh_folder").is_some();
    let body = match args.get("view") {
        Some(view) => view == "body",
        None => custom || opts.camera.is_some(),
    };
    ensure!(
        body || (!custom && opts.camera.is_none()),
        "UV view takes no camera or meshes"
    );
    ensure!(
        opts.project.is_none() || opts.tattoo.is_some() || (body && !custom),
        "Project requires tattoo or a body view using project meshes"
    );
    ensure!(
        opts.pick.is_some() || opts.tattoo.is_some() || opts.png.is_some(),
        "Provide png or a saved tattoo to render"
    );
    if let Some([yaw, pitch, zoom]) = opts.camera {
        ensure!(
            yaw.is_finite() && (-1.57..=1.57).contains(&pitch) && (0.3..=6.).contains(&zoom),
            "Invalid tattoo camera"
        );
    }
    let project = opts
        .project
        .as_deref()
        .map(|s| project::open_page(&project_file(s)?, 0, 0).map(|(p, _, _)| p))
        .transpose()?;
    let (mut spec, png) = if let Some(index) = opts.tattoo {
        let saved = project
            .as_ref()
            .context("Tattoo needs project")?
            .tattoos
            .get(index)
            .context("Tattoo index out of range")?;
        (
            saved.spec.clone(),
            opts.png.unwrap_or_else(|| saved.png.clone()),
        )
    } else {
        (TattooSpec::default(), opts.png.unwrap_or_default())
    };
    spec.female = opts.female.unwrap_or(spec.female);
    spec.set_zone(opts.zone.unwrap_or(spec.zone));
    spec.position = opts.position.unwrap_or(spec.position);
    spec.scale = opts.scale.unwrap_or(spec.scale);
    spec.rotation = opts.rotation.unwrap_or(spec.rotation);
    spec.validate_placement()?;
    let mut view = Placement::default();
    if body {
        let mut files = if custom {
            meshes(args, Some((spec.female, spec.zone)))?
        } else {
            merge_set(
                project.map(|p| p.zone_meshes).unwrap_or_default(),
                &crate::tools::default_freemode_zone_meshes(),
            )
        };
        files.retain(|m| m.female == spec.female);
        ensure!(!files.is_empty(), "No mesh for this gender");
        ensure!(
            opts.pick.is_some() || files.iter().any(|m| m.zone == spec.zone),
            "No mesh for this zone"
        );
        view.load_set(&files)?;
        view.camera = opts.camera.unwrap_or(view.camera);
    }
    view.grid = opts.grid.unwrap_or(true);
    view.flat = !body;
    if let Some(xy) = opts.pick {
        if body {
            view.draw(&spec);
        }
        return text_content(&match view.hit(xy, spec.zone) {
            Some((zone, position)) => json!({"hit":true,"zone":zone,"position":position}),
            None => json!({"hit":false}),
        });
    }
    models::asset(Path::new(&png), &["png"])?;
    view.load_png(Path::new(&png))?;
    let dir = tempfile::tempdir()?;
    let output = dir.path().join("tattoo.png");
    view.save_preview(&spec, &output)?;
    png_content(&output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(name: &str, arguments: Value) -> Result<Value> {
        super::super::call(&json!({"name":name,"arguments":arguments}))
    }

    fn preview(args: Value) -> Result<Value> {
        let result = run("preview_tattoo", args)?;
        if let Some(text) = result["text"].as_str() {
            return Ok(serde_json::from_str(text)?);
        }
        let png = STANDARD.decode(result["data"].as_str().unwrap())?;
        assert_eq!(
            image::load_from_memory(&png)?.into_rgba8().dimensions(),
            (512, 512)
        );
        Ok(result)
    }

    #[test]
    fn tattoo_views_picks_and_managed_mesh_updates() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let png = root.join("wave.png");
        image::RgbaImage::from_fn(32, 32, |x, _| {
            image::Rgba([30, 20, 10, if x < 16 { 255 } else { 0 }])
        })
        .save(&png)?;
        let mesh = root.join("female_left_arm.obj");
        std::fs::write(
            &mesh,
            "v -1 0 -1\nv 1 0 -1\nv 0 0 1\nvt 0 0\nvt 1 0\nvt 0.5 1\nf 1/1 2/2 3/3\n",
        )?;
        let original = root.join("original");
        run(
            "edit_tattoo",
            json!({"name":"wave","png":png,"destination":original,"zone":"LeftArm","female":true,"facing":"TATTOO_BACK","update_group":"ARM_LEFT_UPPER"}),
        )?;
        let parent = original.join("..");
        assert!(preview(json!({"png":parent.join("wave.png")})).is_err());
        let unsafe_output = parent.join("unsafe");
        assert!(
            run(
                "set_tattoo_meshes",
                json!({"project":original,"mesh_folder":root,"destination":unsafe_output})
            )
            .is_err()
        );
        assert!(
            run(
                "export_tattoos",
                json!({"project":original,"destination":unsafe_output})
            )
            .is_err()
        );
        assert!(!root.join("unsafe").exists());
        let uv = preview(json!({"project":original,"tattoo":0}))?;
        let rotated = preview(json!({"png":png,"rotation":90,"grid":false}))?;
        assert_ne!(uv["data"], rotated["data"]);
        let body = preview(json!({"project":original,"tattoo":0,"mesh":mesh,"camera":[0,0,1]}))?;
        assert_ne!(uv["data"], body["data"]);
        let hit = preview(json!({"mesh_folder":root,"female":true,"pick":[0.5,0.5]}))?;
        assert_eq!(hit["zone"], "LeftArm");
        assert!((hit["position"][0].as_f64().unwrap() - 0.5).abs() < 0.02);
        assert_eq!(preview(json!({"mesh":mesh,"pick":[0,0]}))?["hit"], false);
        assert_eq!(
            preview(json!({"zone":"Head","pick":[0.25,0.75]}))?["position"],
            json!([0.25, 0.75])
        );
        let first = root.join("first");
        let second = root.join("second");
        let third = root.join("third");
        let add = json!({"project":original,"mesh_folder":root,"destination":first});
        run("set_tattoo_meshes", add.clone())?;
        assert!(run("set_tattoo_meshes", add).is_err());
        run(
            "set_tattoo_meshes",
            json!({"project":first,"mesh":mesh,"zone":"Head","female":false,"destination":second}),
        )?;
        std::fs::remove_file(&mesh)?;
        run(
            "set_tattoo_meshes",
            json!({"project":second,"mesh":"","zone":"LeftArm","female":true,"destination":third}),
        )?;
        let saved = |dir: &Path| project::open(&dir.join("pack.vcloth"));
        assert!(saved(&original)?.zone_meshes.is_empty());
        assert_eq!(saved(&second)?.zone_meshes.len(), 2);
        let mut revision = saved(&third)?;
        assert_eq!(revision.zone_meshes.len(), 1);
        assert_eq!(revision.zone_meshes[0].zone, TattooZone::Head);
        assert!(Path::new(&revision.zone_meshes[0].path).starts_with(&third));
        revision.tattoos[0].entry = 2;
        project::save(&third.join("pack.vcloth"), &revision)?;
        let reset = root.join("reset");
        let mut edit = json!({"project":third,"tattoo":0,"destination":reset,"template":"","entry":1,"facing":null,"update_group":null});
        assert!(run("edit_tattoo", edit.clone()).is_err());
        assert!(!reset.exists());
        edit.as_object_mut().unwrap().remove("entry");
        run("edit_tattoo", edit)?;
        let design = &saved(&reset)?.tattoos[0];
        assert_eq!(design.entry, 0);
        assert!(design.spec.facing.is_none() && design.spec.update_group.is_none());
        crate::tattoo::validate(design)?;
        assert_eq!(saved(&third)?.tattoos[0].entry, 2);
        let dest = root.join("tattoos");
        let mut args = json!({"project":reset,"destination":dest,"tattoos":[1],"tattoo_outputs":["esx"],"tattoos_dump":true,"inspector":true});
        assert!(run("export_tattoos", args.clone()).is_err());
        assert!(!dest.exists());
        args["tattoos"] = json!([0]);
        run("export_tattoos", args.clone())?;
        assert!(dest.join("fxmanifest.lua").is_file());
        assert!(dest.join("esx-tattooshop.lua.txt").is_file());
        assert!(dest.join("tattoos_dump.json").is_file());
        assert!(dest.join("tattoos-info.json").is_file());
        assert!(!dest.join("AllTattoos.json").exists());
        assert!(run("export_tattoos", args).is_err());
        Ok(())
    }

    #[test]
    fn invalid_placement_does_not_publish() -> Result<()> {
        for args in [
            json!({}),
            json!({"tattoo":0}),
            json!({"view":"uv","mesh":"torso.obj"}),
            json!({"pick":[0,2]}),
            json!({"pick":[0,0],"camera":[0,0,0]}),
            json!({"pick":[0,0],"scale":[0,1]}),
            json!({"mesh":"x.obj","mesh_folder":"x","pick":[0,0]}),
        ] {
            assert!(run("preview_tattoo", args).is_err());
        }
        let dir = tempfile::tempdir()?;
        let original = dir.path().join("project");
        let dest = dir.path().join("new");
        run(
            "create_project",
            json!({"destination":original,"addon":true}),
        )?;
        for fields in [
            json!({"mesh":"a.obj"}),
            json!({"mesh":"","zone":"Head","female":true}),
            json!({"mesh_folder":"x","zone":"Head"}),
            json!({"mesh":"a.ytd","zone":"Head","female":false}),
        ] {
            let mut args = json!({"project":original,"destination":dest});
            args.as_object_mut()
                .unwrap()
                .extend(fields.as_object().unwrap().clone());
            assert!(run("set_tattoo_meshes", args).is_err());
            assert!(!dest.exists());
        }
        Ok(())
    }
}
