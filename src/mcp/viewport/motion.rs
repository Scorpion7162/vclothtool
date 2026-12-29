use super::*;
use crate::preview::animation::{AnimationLibrary, FacialRetarget, FittingPose};
use crate::tools::motion_slots::Source;
use std::path::PathBuf;

const POSES: [(&str, FittingPose); 7] = [
    ("crouch", FittingPose::Crouch),
    ("sit", FittingPose::Sit),
    ("reach_forward", FittingPose::ReachForward),
    ("reach_overhead", FittingPose::ReachOverhead),
    ("torso_twist", FittingPose::TorsoTwist),
    ("crouched_idle", FittingPose::CrouchedIdle),
    ("seated_idle", FittingPose::SeatedIdle),
];

pub(in crate::mcp) fn motion_schema() -> Value {
    let index = json!({"type":"integer","minimum":0});
    let path = json!({"type":"string","minLength":1});
    json!({"type":"object","additionalProperties":false,
    "description":"Select a pose, a .vmotion, or clip index/name from list_animations. Defaults to the item's bundled dictionary. Phase is a fraction of one cycle.",
    "properties":{
        "gender":{"type":"string","enum":["male","female"]},
        "source":path,"pose":{"type":"string","enum":POSES.map(|p|p.0)},
        "clip":index,"name":path,"phase":{"type":"number","minimum":0,"maximum":1},
        "root_motion":{"type":"boolean"},"facial_mapping":path,"expression":index,
        "uv":{"type":"object","additionalProperties":false,
            "properties":{"layer":index,"drawable":index,"shader":index,"target":{"type":"integer","minimum":0,"maximum":65535}},
            "required":["drawable","shader","target"]}
    }})
}

pub(super) fn tools() -> [Value; 3] {
    let mut options = motion_schema()["properties"].take();
    let fields = options.as_object_mut().unwrap();
    for key in ["root_motion", "facial_mapping", "expression", "uv"] {
        fields.remove(key);
    }
    fields.insert(
        "destination".to_string(),
        json!({"type":"string","minLength":1}),
    );
    [
        tool(
            "list_animations",
            "Search the bundled dictionary (default male) or local YCD/XML by clip name. Returns stable zero-based indices and supported poses.",
            true,
            json!({"source":options["source"],"gender":options["gender"],"query":{"type":"string"},
                "offset":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":1,"maximum":200,"default":50}}),
            &[],
        ),
        tool(
            "export_facial_mapping",
            "Write a new facial mapping JSON template for a project item or loose rigged YDD. Select a local dictionary clip by name or index. Edit target tags and pass as motion.facial_mapping.",
            false,
            json!({"source":options["source"],"clip":options["clip"],"name":options["name"],
                "project":options["source"],"item":options["clip"],"alternate":options["clip"],
                "model":options["source"],"destination":options["destination"]}),
            &["source", "destination"],
        ),
        tool(
            "save_motion",
            "Write a new .vmotion preset for this gender using a fitting pose or a clip from a local or bundled dictionary.",
            false,
            options,
            &["gender", "destination"],
        ),
    ]
}

fn gender(args: &Value, female: bool) -> Result<bool> {
    Ok(match args.get("gender") {
        None => female,
        Some(v) if v == "female" => true,
        Some(v) if v == "male" => false,
        _ => anyhow::bail!("Choose male or female"),
    })
}

fn dictionary(
    path: Option<&Path>,
    female: bool,
    saving: bool,
) -> Result<(AnimationLibrary, Option<Source>)> {
    if let Some(path) = path {
        models::asset(path, &["ycd", "xml"])?;
        if saving {
            return Source::import(path);
        }
        return Ok((AnimationLibrary::open(path)?, None));
    }
    Ok((
        AnimationLibrary::generic_run(female)?.0,
        saving.then(|| Source::bundled(female)),
    ))
}

pub(super) fn list(args: &Value) -> Result<Value> {
    let (offset, limit) = page_args(args, 50, 200)?;
    let source: Option<PathBuf> = args
        .get("source")
        .map(serde::Deserialize::deserialize)
        .transpose()?;
    let (library, _) = dictionary(source.as_deref(), gender(args, false)?, false)?;
    let query = args["query"].as_str().unwrap_or("").trim().to_lowercase();
    let mut rows = Vec::new();
    let mut total = 0u64;
    for (index, c) in library.clips().iter().enumerate() {
        if !query.is_empty() && !c.name().to_lowercase().contains(&query) {
            continue;
        }
        if total >= offset && rows.len() < limit as usize {
            rows.push(json!({"clip":index,"name":c.name(),"seconds":c.duration(),"root_motion":c.has_root_motion(),
                "facial":c.has_facial_tracks(),"uv_targets":c.uv_targets()}));
        }
        total += 1;
    }
    let end = offset.saturating_add(rows.len() as u64);
    text_content(
        &json!({"total":total,"clips":rows,"next_offset":(end<total).then_some(end),"poses":POSES.map(|p|p.0)}),
    )
}

fn select(
    args: &Value,
    female: bool,
    saving: bool,
) -> Result<(AnimationLibrary, usize, f32, Option<Source>)> {
    let source: Option<PathBuf> = args
        .get("source")
        .map(serde::Deserialize::deserialize)
        .transpose()?;
    let phase = args
        .get("phase")
        .map(serde::Deserialize::deserialize)
        .transpose()?;
    ensure!(
        phase.is_none_or(|v: f32| (0.0..=1.).contains(&v)),
        "Phase must be between 0 and 1"
    );
    let clip = args
        .get("clip")
        .map(serde::Deserialize::deserialize)
        .transpose()?;
    let name = args["name"].as_str();
    if let Some(pose) = args["pose"].as_str() {
        ensure!(
            source.is_none() && clip.is_none() && name.is_none(),
            "Use pose separately from source, clip and name"
        );
        let (_, pose) = POSES
            .iter()
            .find(|(key, _)| *key == pose)
            .context("Unknown fitting pose")?;
        return Ok((
            AnimationLibrary::pose(*pose),
            0,
            phase.unwrap_or(0.5),
            saving.then(|| Source::fitting(female, *pose)),
        ));
    }
    if let Some(path) = source.as_deref().filter(|p| {
        p.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("vmotion"))
    }) {
        ensure!(
            clip.is_none() && name.is_none(),
            "A motion preset already selects a clip"
        );
        models::asset(path, &["vmotion"])?;
        let preset = Source::open_preset(path, female)?;
        return Ok((
            preset.library,
            preset.index,
            phase.unwrap_or(preset.phase),
            Some(preset.source),
        ));
    }
    ensure!(
        clip.is_some() ^ name.is_some(),
        "Choose one clip index or exact name"
    );
    let (library, source) = dictionary(source.as_deref(), female, saving)?;
    let index = if let Some(index) = clip {
        ensure!(index < library.clips().len(), "Clip index out of range");
        index
    } else {
        let mut matches = library
            .clips()
            .iter()
            .enumerate()
            .filter(|(_, c)| Some(c.name()) == name);
        let (index, _) = matches
            .next()
            .context("Unknown clip name. Use list_animations")?;
        ensure!(
            matches.next().is_none(),
            "Ambiguous clip name. Use a clip index"
        );
        index
    };
    Ok((library, index, phase.unwrap_or(0.), source))
}

pub(super) fn save(args: &Value) -> Result<Value> {
    let female = gender(args, false)?;
    let path = Path::new(
        args["destination"]
            .as_str()
            .context("Expected destination")?,
    );
    crate::grzy::local(path)?;
    let (library, index, phase, source) = select(args, female, true)?;
    source
        .context("Dictionary exceeds 256 MiB")?
        .save_new(path, female, index, phase)?;
    text_content(
        &json!({"destination":path,"name":library.clips()[index].name(),"clip":index,"phase":phase}),
    )
}

pub(super) fn template(args: &Value) -> Result<Value> {
    let dest = Path::new(
        args["destination"]
            .as_str()
            .context("Expected destination")?,
    );
    crate::grzy::local(dest)?;
    ensure!(
        dest.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("json")),
        "Choose a new .json file"
    );
    let (project, model, _) = models::resolve(args)?;
    let female = project
        .as_ref()
        .is_some_and(|p| p.items[0].gender == "female");
    let (library, index, _, _) = select(args, female, false)?;
    let clip = &library.clips()[index];
    let view = Preview::load(&model, None)?;
    FacialRetarget::template(clip, &view, dest)?;
    text_content(
        &json!({"destination":dest,"clip":index,"name":clip.name(),"sources":clip.facial_source_tags().len()}),
    )
}

pub(in crate::mcp) fn apply_motion(view: &mut Preview, args: &Value, female: bool) -> Result<()> {
    let (library, index, phase, _) = select(args, gender(args, female)?, false)?;
    let mut clip = library.clips()[index].clone();
    if let Some(path) = args["facial_mapping"].as_str() {
        let path = Path::new(path);
        models::asset(path, &["yed", "json"])?;
        let choices = FacialRetarget::open(path)?.choices(&clip, view)?;
        let index = args["expression"].as_u64().unwrap_or(0) as usize;
        clip = view.retarget_facial_clip(
            &clip,
            choices
                .get(index)
                .context("Facial expression out of range")?,
        )?;
    } else {
        ensure!(
            args.get("expression").is_none(),
            "expression needs facial_mapping"
        );
    }
    view.animation_root_motion = args["root_motion"].as_bool().unwrap_or(false);
    ensure!(
        !view.animation_root_motion || clip.has_root_motion(),
        "Clip has no root motion"
    );
    view.animation = Some(clip.clone());
    if let Some(uv) = args.get("uv") {
        let material = crate::preview::UvMaterial {
            layer: uv["layer"].as_u64().unwrap_or(0) as usize,
            drawable: serde::Deserialize::deserialize(&uv["drawable"])?,
            shader: serde::Deserialize::deserialize(&uv["shader"])?,
        };
        view.set_animation_uv_binding(
            material,
            Some(serde::Deserialize::deserialize(&uv["target"])?),
        )?;
    }
    ensure!(
        (clip.fitting_pose().is_some() && view.supports_fitting_pose())
            || view.animation_matches(&clip) > 0
            || (clip.has_uv_tracks() && view.animation_uv_matches(&clip)),
        "Choose a clip with matching bones or UV materials, or a fitting pose with a weighted freemode skeleton"
    );
    view.pose_phase = Some(phase);
    Ok(())
}
