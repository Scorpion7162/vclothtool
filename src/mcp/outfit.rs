use crate::{
    outfit::{self, Appearance, Scene},
    pack::Item,
    preview::{
        Preview, RenderMode,
        lighting::{HdrPanorama, Lighting, LightingPreset},
    },
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;

pub(super) fn schema() -> Value {
    let index = json!({"type":"integer","minimum":0});
    let path = json!({"type":"string","minLength":1});
    let flag = json!({"type":"boolean"});
    json!({
        "project":path,"destination":path,"item":index,"texture":index,
        "alternate":{"type":"integer","minimum":0,"description":"Zero-based active alternate. Omit for the base model."},
        "entry":index,"lod":{"type":"integer","minimum":0,"maximum":3},
        "lighting":{"type":"string","enum":["Studio","Soft","Contrast","Rim","Overcast","Neutral","Game"]},
        "hour":{"type":"integer","minimum":0,"maximum":23},
        "skin_highlights":{"type":"string","enum":["Soft","Matte","Original"]},
        "panorama":path,
        "flat_maps":flag,"only_active":flag,"heel":flag,"hair":flag,"tint":flag,
        "hide_default_ped":{"type":"boolean","description":"Hide the bundled character when no custom body is visible."},
        "bulk_only":{"type":"boolean","description":"Keep additional garments marked without previewing them."},
        "highlight_missing":flag,"floor":flag,
        "pinned_floor":{"type":"number","description":"Desktop fitting grid height in model coordinates. Enables the grid."},
        "bodies":{"type":"array","maxItems":outfit::MAX_BODIES,"items":{"type":"object","additionalProperties":false,
            "properties":{"model":path,"textures":{"type":"array","maxItems":1024,"items":path},
            "texture":index,"hidden":flag},"required":["model"]}},
        "layers":{"type":"array","maxItems":31,"items":{"type":"object","additionalProperties":false,
            "properties":{"item":index,"texture":index,"hidden":flag},"required":["item"]}},
        "camera":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"},"description":"Yaw and pitch in radians, then zoom from 0.1 to 8."},
        "pan":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","minimum":-4,"maximum":4}},
        "wire":flag,"skeleton":flag,"preview_rules":flag,"reduce_clipping":flag,
        "render_mode":{"type":"string","enum":["Lit","Unlit","Clay","Normals","Checker"]}
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Layer {
    item: usize,
    texture: Option<usize>,
    #[serde(default)]
    hidden: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Body {
    model: PathBuf,
    #[serde(default)]
    textures: Vec<PathBuf>,
    texture: Option<usize>,
    #[serde(default)]
    hidden: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    #[serde(rename = "project")]
    _project: Option<String>,
    destination: Option<PathBuf>,
    alternate: Option<usize>,
    lod: Option<usize>,
    #[serde(default)]
    entry: usize,
    lighting: Option<String>,
    #[serde(default)]
    skin_highlights: crate::preview::lighting::SkinHighlights,
    hour: Option<u8>,
    panorama: Option<PathBuf>,
    #[serde(default)]
    flat_maps: bool,
    #[serde(default)]
    highlight_missing: bool,
    floor: Option<bool>,
    pinned_floor: Option<f32>,
    #[serde(default)]
    only_active: bool,
    #[serde(default)]
    hide_default_ped: bool,
    #[serde(default)]
    bulk_only: bool,
    #[serde(default)]
    heel: bool,
    #[serde(default)]
    hair: bool,
    #[serde(default)]
    tint: bool,
    item: usize,
    texture: Option<usize>,
    #[serde(default)]
    layers: Vec<Layer>,
    #[serde(default)]
    bodies: Vec<Body>,
    camera: Option<[f32; 3]>,
    #[serde(default)]
    pan: [f32; 2],
    #[serde(default)]
    wire: bool,
    #[serde(default)]
    skeleton: bool,
    #[serde(default)]
    preview_rules: bool,
    #[serde(default)]
    reduce_clipping: bool,
    #[serde(default)]
    render_mode: RenderMode,
}

pub(super) fn save(args: &Value, items: &[Item]) -> Result<Value> {
    let path = std::path::Path::new(
        args["destination"]
            .as_str()
            .context("Expected destination")?,
    );
    crate::grzy::local(path)?;
    ensure!(
        path.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("voutfit"))
            && !path.try_exists()?,
        "Choose a new .voutfit file"
    );
    let scene = scene(args, items)?;
    outfit::save_new(path, items, &scene)?;
    Ok(
        json!({"destination":path,"item":scene.index,"layers":scene.selected.len(),"hidden":scene.hidden_layers.len(),
            "bodies":scene.base.len(),"hidden_bodies":scene.hidden_bodies.len()}),
    )
}

pub(super) fn panorama(file: &std::path::Path) -> Result<std::sync::Arc<HdrPanorama>> {
    crate::grzy::local(file)?;
    ensure!(
        crate::project::store::unlinked(file)?.is_some_and(|m| m.is_file()),
        "Choose a local HDR or EXR file"
    );
    Ok(std::sync::Arc::new(HdrPanorama::open(file)?))
}

pub(super) fn scene(args: &Value, items: &[Item]) -> Result<Scene> {
    let request: Request = serde::Deserialize::deserialize(args)?;
    ensure!(
        request.layers.len() <= 31,
        "Use at most 31 additional garments"
    );
    let check = |index: usize, texture: Option<usize>| -> Result<usize> {
        let item = items.get(index).context("Outfit item out of range")?;
        let texture = texture.unwrap_or_else(|| item.default_variation());
        ensure!(
            !item.reserved_drawable
                && texture < item.textures.len().max(1)
                && !item.reserved_textures.contains(&texture),
            "Choose a filled garment and variation for item {index}"
        );
        Ok(texture)
    };
    let active_texture = check(request.item, request.texture)?;
    let item = &items[request.item];
    let model = super::render_model(item, args)?;
    // Inline scenes decode during composition. Saved presets also need a preflight.
    if request.destination.is_some()
        && (request.lod.is_some() || request.alternate.is_some() || request.entry != 0)
    {
        let texture = item.textures.get(active_texture).map(std::path::Path::new);
        Preview::load_at(model, texture, request.lod, request.entry)?;
    }
    let preset = match (request.lighting.as_deref(), request.hour) {
        (None, Some(hour @ 0..=23)) => LightingPreset::Hour(hour),
        (None | Some("Studio"), None) => LightingPreset::Studio,
        (Some("Soft"), None) => LightingPreset::Soft,
        (Some("Contrast"), None) => LightingPreset::Contrast,
        (Some("Rim"), None) => LightingPreset::Rim,
        (Some("Overcast"), None) => LightingPreset::Overcast,
        (Some("Neutral"), None) => LightingPreset::Neutral,
        (Some("Game"), None) => LightingPreset::Game,
        _ => anyhow::bail!("Choose one lighting preset or an hour from 0 to 23"),
    };
    let panorama = request.panorama.as_deref().map(panorama).transpose()?;
    let floor = request.floor.unwrap_or(request.pinned_floor.is_some());
    ensure!(
        request.pinned_floor.is_none_or(|z| floor && z.is_finite()),
        "Pinned height requires a visible fitting floor"
    );
    let mut scene = Scene {
        appearance: Appearance {
            lighting: Lighting {
                preset,
                panorama,
                skin_highlights: request.skin_highlights,
            },
            flat_maps: request.flat_maps,
            highlight_missing: request.highlight_missing,
            floor,
            pinned_floor: request.pinned_floor,
            only_active: request.only_active,
            hide_default_ped: request.hide_default_ped,
            bulk_only: request.bulk_only,
            skeleton: request.skeleton,
            preview_rules: request.preview_rules,
            reduce_clipping: request.reduce_clipping,
            render_mode: request.render_mode,
        },
        index: request.item,
        alt: request.alternate.map_or(0, |n| n + 1),
        entry: request.entry,
        lod: request.lod,
        heel: request.heel,
        hair: request.hair,
        tint: request.tint,
        texture: active_texture,
        camera: request.camera.unwrap_or(super::DEFAULT_PREVIEW_CAMERA),
        pan: request.pan,
        wire: request.wire,
        ..Default::default()
    };
    for layer in request.layers {
        let texture = check(layer.item, layer.texture)?;
        ensure!(
            layer.item != scene.index && scene.selected.insert(layer.item),
            "Duplicate outfit garment"
        );
        scene.variations.insert(layer.item, texture);
        if layer.hidden {
            scene.hidden_layers.insert(layer.item);
        }
    }
    ensure!(
        request.bodies.len() <= outfit::MAX_BODIES,
        "Too many body meshes"
    );
    ensure!(
        scene.selected.len() - scene.hidden_layers.len()
            + request.bodies.iter().filter(|body| !body.hidden).count()
            <= 31,
        "Use at most 32 visible meshes including the active garment"
    );
    outfit::validate_camera(scene.camera, scene.pan)?;
    let mut remaining = outfit::MAX_BODY_TOTAL;
    for (index, body) in request.bodies.into_iter().enumerate() {
        ensure!(body.textures.len() <= 1024, "Too many body textures");
        if let Some(choice) = body.texture {
            ensure!(
                choice < body.textures.len(),
                "Body {index} texture out of range"
            );
            scene.body_choices.insert(index, choice);
        }
        outfit::body_extension(&body.model)?;
        for path in &body.textures {
            outfit::texture_extension(path)?;
        }
        for source in std::iter::once(&body.model).chain(&body.textures) {
            crate::grzy::local(source)?;
            let bytes = crate::project::store::unlinked(source)?
                .filter(|m| m.is_file())
                .with_context(|| format!("Missing body asset {}", source.display()))?
                .len();
            ensure!(
                bytes <= remaining.min(outfit::MAX_BODY),
                "Outfit body assets too large"
            );
            remaining -= bytes;
        }
        if body.hidden {
            scene.hidden_bodies.insert(index);
        }
        if !body.textures.is_empty() {
            scene.body_textures.insert(index, body.textures);
        }
        scene.base.push(body.model);
    }
    Ok(scene)
}
