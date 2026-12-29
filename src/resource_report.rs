use crate::{pack, project::Project};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};

pub struct ProjectInput<'a> {
    pub path: &'a Path,
    pub project: &'a Project,
}

#[derive(Clone, Copy, Ord, PartialOrd, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    ResourceName,
    CollectionId,
    StreamedModelName,
    SlotAssignment,
    SourceModelName,
    MakeupSlot,
    OverlayPreset,
    OverlayDictionary,
    TattooShopId,
    StreamedPhysicsName,
    StreamedTextureName,
}

#[derive(Serialize)]
struct Duplicate {
    kind: Kind,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    gender: Option<String>,
    projects: Vec<PathBuf>,
}

#[derive(Serialize)]
struct Asset {
    path: PathBuf,
    bytes: Option<u64>,
    error: Option<String>,
}

#[derive(Serialize)]
struct ProjectReport {
    path: PathBuf,
    name: String,
    target: &'static str,
    mode: &'static str,
    total_bytes: u128,
    assets: Vec<Asset>,
}

#[derive(Serialize)]
struct Report {
    projects: Vec<ProjectReport>,
    duplicates: Vec<Duplicate>,
}

type Claims = BTreeMap<(Kind, String, Option<String>), Vec<usize>>;

// Projects are visited in tab order. Repeated claims from a single project
// are adjacent for each key, so we need no per-key tree to track owners.
fn add_owner(owners: &mut Vec<usize>, tab: usize) {
    if owners.last() != Some(&tab) {
        owners.push(tab);
    }
}

// One bit per exported letter. Replacement textures can have holes before Z.
type Variations = BTreeMap<(String, &'static str), BTreeMap<usize, u32>>;
fn collect_claims(
    project: &Project,
    name: &str,
    tab: usize,
    indexes: Option<(&mut Claims, &mut Variations)>,
) -> Result<()> {
    let (project, _) = project.fivem_build_plan()?;
    if project.items.is_empty() && project.tattoos.is_empty() && project.makeup.is_empty() {
        return Ok(());
    }
    let assets = crate::tattoo::asset_names(&project.tattoos)?;
    let expanded = pack::export_items(&project.items, project.addon)?;
    // Keep the validation above even when cross-project conflicts are impossible.
    let Some((claims, variations)) = indexes else {
        return Ok(());
    };
    let mut claim = |kind, name| {
        add_owner(claims.entry((kind, name, None)).or_default(), tab);
    };
    claim(Kind::ResourceName, name.to_owned());
    for slot in project.makeup.keys() {
        claim(Kind::MakeupSlot, slot.clone());
    }
    for (d, asset) in project.tattoos.iter().zip(assets) {
        let (collection, preset) = d.spec.identity();
        claim(Kind::OverlayPreset, format!("{collection}/{preset}"));
        claim(Kind::OverlayDictionary, format!("{asset}.ytd"));
        if d.spec.shop {
            claim(
                Kind::TattooShopId,
                crate::tattoo::resolved_shop_id(&d.spec, &asset).to_string(),
            );
        }
    }
    let mut genders = BTreeMap::new();
    for item in expanded.iter().map(|row| row.as_ref()) {
        if project.addon
            && let Some(mask) = item
                .first_person_mask
                .as_ref()
                .filter(|mask| mask.custom.is_some())
        {
            claim(
                Kind::StreamedModelName,
                format!("{}.ydr", mask.model.to_ascii_lowercase()),
            );
        }
        if matches!(item.gender.as_str(), "male" | "female")
            && pack::SLOTS.contains(&item.slot.as_str())
        {
            genders
                .entry(item.gender.as_str())
                .or_insert_with(BTreeMap::new)
                .entry(item.slot.as_str())
                .or_insert_with(Vec::new)
                .push(item);
        }
    }
    for (gender, slots) in genders {
        let ped = if gender == "male" {
            "mp_m_freemode_01"
        } else {
            "mp_f_freemode_01"
        };
        for (dlc, slots) in project.layout().pages(name, gender, slots, project.addon) {
            if project.addon {
                claim(Kind::CollectionId, format!("{ped}_{dlc}"));
            }
            for (slot, items) in slots {
                let prop = slot.starts_with("p_");
                let namespace = if project.addon {
                    format!("{ped}_{dlc}")
                } else {
                    ped.to_owned()
                };
                let prefix = match (project.addon, prop) {
                    (true, true) => format!("{ped}_p_{dlc}"),
                    (false, true) => format!("{ped}_p"),
                    _ => namespace.clone(),
                };
                for (position, item) in items.into_iter().enumerate() {
                    let index = if project.addon {
                        position as u32
                    } else {
                        item.index
                    };
                    claim(
                        Kind::SlotAssignment,
                        format!("{namespace}^{slot}_{index:03}"),
                    );
                    let suffix = if prop {
                        ""
                    } else if item.suffix == "r" {
                        "_r"
                    } else {
                        "_u"
                    };
                    let model = format!("{prefix}^{slot}_{index:03}{suffix}");
                    claim(Kind::StreamedModelName, format!("{model}.ydd"));
                    if item.physics.is_some() {
                        claim(Kind::StreamedPhysicsName, format!("{model}.yld"));
                    }
                    if !item.textures.is_empty() {
                        let kind = if prop {
                            ""
                        } else if item.suffix == "r" {
                            "_whi"
                        } else {
                            "_uni"
                        };
                        let key = (format!("{prefix}^{slot}_diff_{index:03}_"), kind);
                        let mut letters = (1u32 << item.textures.len().min(26)) - 1;
                        if !project.addon {
                            for &gap in item.texture_gaps.range(..26) {
                                letters &= !(1 << gap);
                            }
                        }
                        *variations.entry(key).or_default().entry(tab).or_default() |= letters;
                    }
                    for alternate in 1..=item.alternates.len() {
                        claim(Kind::StreamedModelName, format!("{model}_{alternate}.ydd"));
                    }
                }
            }
        }
    }
    // Source filenames are reused between male and female folders. Actual
    // streamed filenames above still share the runtime namespace.
    for item in expanded.iter().map(|row| row.as_ref()) {
        if let Some(file) = Path::new(&item.model).file_name() {
            let owners = claims
                .entry((
                    Kind::SourceModelName,
                    file.to_string_lossy().to_ascii_lowercase(),
                    Some(item.gender.clone()),
                ))
                .or_default();
            add_owner(owners, tab);
        }
    }
    Ok(())
}

fn collect_assets(input: &ProjectInput<'_>) -> Result<Vec<Asset>> {
    let root = input.path.parent().unwrap_or(Path::new("."));
    let mut paths = BTreeSet::new();
    input.project.validate_metadata()?;
    for name in input.project.asset_paths() {
        let path = Path::new(name);
        let resolved = if path.is_absolute() {
            path.to_owned()
        } else {
            root.join(path)
        };
        ensure!(resolved.to_str().is_some(), "Non-UTF-8 asset path");
        paths.insert(resolved);
    }
    let mut assets: Vec<_> = paths
        .into_iter()
        .map(|path| {
            let (bytes, error) = match fs::metadata(&path) {
                Ok(metadata) if metadata.is_file() => (Some(metadata.len()), None),
                Ok(_) => (None, Some("Expected a regular file".to_owned())),
                Err(error) => (None, Some(error.to_string())),
            };
            Asset { path, bytes, error }
        })
        .collect();
    // Paths are unique, so the total ordering needs no stable-sort scratch space.
    assets.sort_unstable_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
    Ok(assets)
}

fn build_named(projects: &[ProjectInput<'_>], names: &[Option<String>]) -> Result<Report> {
    ensure!(
        !projects.is_empty(),
        "Open a project before creating a resource report"
    );
    let mut reports = Vec::with_capacity(projects.len());
    let mut claims = Claims::new();
    let mut variations = Variations::new();
    for (tab, input) in projects.iter().enumerate() {
        let name = names
            .get(tab)
            .and_then(Option::as_deref)
            .or_else(|| input.path.file_stem().and_then(|s| s.to_str()))
            .context("Missing resource name")?
            .to_ascii_lowercase();
        let assets = collect_assets(input)
            .with_context(|| format!("Reading assets for {}", input.path.display()))?;
        let indexes = (projects.len() > 1).then_some((&mut claims, &mut variations));
        collect_claims(input.project, &name, tab, indexes)
            .with_context(|| format!("Checking {}", input.path.display()))?;
        reports.push(ProjectReport {
            path: input.path.to_owned(),
            name,
            target: "FiveM GTA V",
            mode: if input.project.addon {
                "add-on"
            } else {
                "replacement"
            },
            total_bytes: assets
                .iter()
                .filter_map(|asset| asset.bytes)
                .map(u128::from)
                .sum(),
            assets,
        });
    }
    for ((prefix, suffix), tabs) in variations {
        if tabs.len() < 2 {
            continue;
        }
        let mut used = 0u32;
        let mut shared = 0u32;
        for &letters in tabs.values() {
            shared |= used & letters;
            used |= letters;
        }
        while shared != 0 {
            let n = shared.trailing_zeros();
            shared &= shared - 1;
            let owners: Vec<_> = tabs
                .iter()
                .filter_map(|(&tab, &letters)| (letters & (1 << n) != 0).then_some(tab))
                .collect();
            let letter = (b'a' + n as u8) as char;
            claims.insert(
                (
                    Kind::StreamedTextureName,
                    format!("{prefix}{letter}{suffix}.ytd"),
                    None,
                ),
                owners,
            );
        }
    }
    let duplicates = claims
        .into_iter()
        .filter(|(_, tabs)| tabs.len() > 1)
        .map(|((kind, name, gender), tabs)| Duplicate {
            kind,
            name,
            gender,
            projects: tabs
                .into_iter()
                .map(|tab| reports[tab].path.clone())
                .collect(),
        })
        .collect();
    Ok(Report {
        projects: reports,
        duplicates,
    })
}

#[derive(serde::Deserialize, Default, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ReportView {
    #[default]
    Duplicates,
    Assets,
    Missing,
}

pub(crate) fn page(
    projects: &[ProjectInput<'_>],
    names: &[Option<String>],
    view: ReportView,
    offset: u64,
    limit: u64,
) -> Result<serde_json::Value> {
    use serde_json::json;
    let report = build_named(projects, names)?;
    let summaries:Vec<_>=report.projects.iter().map(|p|json!({
        "path":p.path,"name":p.name,"mode":p.mode,"target":p.target,"total_bytes":p.total_bytes,
        "assets":p.assets.len(),"missing":p.assets.iter().filter(|a|a.bytes.is_none()).count()
    })).collect();
    let conflicts = report
        .duplicates
        .iter()
        .filter(|d| d.kind != Kind::SourceModelName)
        .count();
    let total = report.duplicates.len();
    if !matches!(view, ReportView::Duplicates) {
        let missing_only = matches!(view, ReportView::Missing);
        let count = report
            .projects
            .iter()
            .map(|p| {
                if missing_only {
                    p.assets.iter().filter(|a| a.bytes.is_none()).count()
                } else {
                    p.assets.len()
                }
            })
            .sum::<usize>();
        let start = offset.min(count as u64) as usize;
        let rows: Vec<_> = report.projects.iter().enumerate()
            .flat_map(|(index,p)| p.assets.iter().map(move |a| (index,a)))
            .filter(|(_,a)| !missing_only || a.bytes.is_none())
            .skip(start).take(limit as usize)
            .map(|(index,a)| json!({"project_index":index,"path":a.path,"bytes":a.bytes,"error":a.error}))
            .collect();
        let end = start + rows.len();
        return Ok(
            json!({"projects":summaries,"export_conflicts":conflicts,"shared_source_names":total-conflicts,
            "offset":offset,"next_offset":(end<count).then_some(end),"total":count,"assets":rows}),
        );
    }
    let start = offset.min(total as u64) as usize;
    let end = (start + limit as usize).min(total);
    Ok(
        json!({"projects":summaries,"export_conflicts":conflicts,"shared_source_names":total-conflicts,
        "offset":offset,"next_offset":(end<total).then_some(end),"duplicates":&report.duplicates[start..end]}),
    )
}

pub fn write(path: &Path, projects: &[ProjectInput<'_>]) -> Result<String> {
    let report = build_named(projects, &[])?;
    if let Ok(destination) = path.canonicalize() {
        for project in &report.projects {
            let mut inputs = std::iter::once(&project.path)
                .chain(project.assets.iter().map(|asset| &asset.path));
            ensure!(
                !inputs.any(|input| input
                    .canonicalize()
                    .is_ok_and(|source| source == destination)),
                "Choose a report destination separate from the project and its assets"
            );
        }
    }
    let checked = report.projects.len();
    let assets: usize = report.projects.iter().map(|p| p.assets.len()).sum();
    let missing = report
        .projects
        .iter()
        .flat_map(|p| &p.assets)
        .filter(|asset| asset.bytes.is_none())
        .count();
    let conflicts = report
        .duplicates
        .iter()
        .filter(|duplicate| duplicate.kind != Kind::SourceModelName)
        .count();
    let source_names = report.duplicates.len() - conflicts;
    let parent = path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut output = tempfile::NamedTempFile::new_in(parent)?;
    {
        let mut writer = BufWriter::with_capacity(64 * 1024, &mut output);
        serde_json::to_writer_pretty(&mut writer, &report)?;
        writer.write_all(b"\n")?;
        writer.flush()?;
    }
    output.as_file().sync_all()?;
    output
        .persist(path)
        .with_context(|| format!("Saving resource report to {}", path.display()))?;
    Ok(format!(
        "{checked} projects · {assets} asset references · {missing} missing or unreadable · {conflicts} export conflicts · {source_names} shared source model names"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(gender: &str, slot: &str, index: u32, model: &str) -> pack::Item {
        pack::Item {
            gender: gender.into(),
            slot: slot.into(),
            index,
            model: model.into(),
            ..Default::default()
        }
    }

    #[test]
    fn replacement_texture_conflicts_track_owners_of_each_exported_letter() -> Result<()> {
        let project = |gaps: &[usize]| {
            let mut row = item("male", "jbib", 7, "top.ydd");
            row.textures = vec!["tex.ytd".into(); 4];
            row.texture_gaps = gaps.iter().copied().collect();
            row.reserved_textures = row.texture_gaps.clone();
            Project {
                items: vec![row],
                ..Default::default()
            }
        };
        let mut a = project(&[0, 2]);
        let mut b = project(&[]);
        let c = project(&[0, 1, 2]);
        fn input<'a>(project: &'a Project, path: &'a Path) -> ProjectInput<'a> {
            ProjectInput { project, path }
        }
        let left = Path::new("left.vcloth");
        let right = Path::new("right.vcloth");
        let last = Path::new("last.vcloth");
        let report = build_named(&[input(&a, left), input(&b, right), input(&c, last)], &[])?;
        let textures: Vec<_> = report
            .duplicates
            .iter()
            .filter(|d| d.kind == Kind::StreamedTextureName)
            .collect();
        assert_eq!(textures.len(), 2);
        assert_eq!(textures[0].name, "mp_m_freemode_01^jbib_diff_007_b_uni.ytd");
        assert_eq!(textures[0].projects, [left, right]);
        assert_eq!(textures[1].name, "mp_m_freemode_01^jbib_diff_007_d_uni.ytd");
        assert_eq!(textures[1].projects, [left, right, last]);

        // Add-ons do stream the reserved placeholders.
        a.addon = true;
        b.addon = true;
        b.collection_name = "left".into();
        let report = build_named(&[input(&a, left), input(&b, right)], &[])?;
        assert_eq!(
            report
                .duplicates
                .iter()
                .filter(|d| d.kind == Kind::StreamedTextureName)
                .count(),
            4
        );
        Ok(())
    }

    #[test]
    fn build_tags_change_claims_without_hiding_source_assets() -> Result<()> {
        let mut removed = item("male", "jbib", 0, "removed.ydd");
        removed.tags.push("skip".into());
        removed.suffix = "r".into();
        let mut kept = item("male", "jbib", 1, "kept.ydd");
        kept.textures.push("blue.ytd".into());
        let mut blank = item("male", "jbib", 2, "blank.ydd");
        blank.tags.push("blank".into());
        blank.textures = vec!["red.ytd".into(); 27];
        blank.physics = Some("cloth.yld".into());
        let a = Project {
            addon: true,
            items: vec![removed, kept, blank],
            remove_from_build_tags: vec!["skip".into()],
            keep_empty_slot_tags: vec!["blank".into()],
            ..Default::default()
        };
        let mut other = item("male", "jbib", 0, "removed.ydd");
        other.textures.push("other.ytd".into());
        other.physics = Some("other.yld".into());
        let b = Project {
            addon: true,
            collection_name: "left".into(),
            items: vec![other; 4],
            ..Default::default()
        };
        let inputs = [
            ProjectInput {
                project: &a,
                path: Path::new("left.vcloth"),
            },
            ProjectInput {
                project: &b,
                path: Path::new("right.vcloth"),
            },
        ];
        let report = build_named(&inputs, &[])?;
        assert!(
            report.projects[0]
                .assets
                .iter()
                .any(|a| a.path.ends_with("removed.ydd"))
        );
        let names = |kind| {
            report
                .duplicates
                .iter()
                .filter(|d| d.kind == kind)
                .map(|d| d.name.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(Kind::StreamedModelName),
            [
                "mp_m_freemode_01_left^jbib_000_u.ydd",
                "mp_m_freemode_01_left^jbib_001_u.ydd",
            ]
        );
        assert_eq!(
            names(Kind::StreamedTextureName),
            ["mp_m_freemode_01_left^jbib_diff_000_a_uni.ytd"]
        );
        assert_eq!(names(Kind::SlotAssignment).len(), 2);
        assert!(names(Kind::StreamedPhysicsName).is_empty());
        assert!(names(Kind::SourceModelName).is_empty());
        Ok(())
    }

    #[test]
    fn keeps_collection_model_and_slot_claims_separate() -> Result<()> {
        let a = Project {
            items: vec![item("male", "jbib", 8, "shirt.ydd"); 129],
            addon: true,
            ..Default::default()
        };
        let mut second = item("male", "jbib", 77, "other.ydd");
        second.suffix = "r".into();
        let b = Project {
            items: vec![second],
            addon: true,
            ..Default::default()
        };
        let c = Project {
            items: vec![item("female", "jbib", 0, "shirt.ydd")],
            addon: true,
            ..Default::default()
        };
        let inputs = [
            ProjectInput {
                path: Path::new("a/pack.vcloth"),
                project: &a,
            },
            ProjectInput {
                path: Path::new("b/PACK_02.vcloth"),
                project: &b,
            },
            ProjectInput {
                path: Path::new("c/other.vcloth"),
                project: &c,
            },
        ];
        let report = build_named(&inputs, &[])?;
        let duplicates: Vec<_> = report
            .duplicates
            .iter()
            .map(|d| (d.kind, d.name.as_str()))
            .collect();
        assert!(duplicates.contains(&(Kind::CollectionId, "mp_m_freemode_01_pack_02")));
        assert!(duplicates.contains(&(Kind::SlotAssignment, "mp_m_freemode_01_pack_02^jbib_000")));
        assert!(!duplicates.iter().any(|d| d.0 == Kind::SourceModelName));
        assert!(!duplicates.iter().any(|d| d.0 == Kind::StreamedModelName));
        assert_eq!(duplicates.len(), 2);
        let mut d = c.clone();
        d.items[0].gender = "male".into();
        let mut inputs = Vec::from(inputs);
        inputs.push(ProjectInput {
            path: Path::new("d/fourth.vcloth"),
            project: &d,
        });
        let report = build_named(&inputs, &[])?;
        let source = report
            .duplicates
            .iter()
            .find(|d| d.kind == Kind::SourceModelName)
            .unwrap();
        assert_eq!(source.gender.as_deref(), Some("male"));
        assert_eq!(source.name, "shirt.ydd");
        assert_eq!(source.projects, [inputs[0].path, inputs[3].path]);
        Ok(())
    }

    #[test]
    fn report_checks_replacement_conflicts_and_writes_file_sizes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let model = dir.path().join("shirt.ydd");
        fs::write(&model, b"model")?;
        let mut drawable = item("female", "jbib", 9, "shirt.ydd");
        drawable.textures = vec!["missing.ytd".into()];
        drawable.physics = Some("folder.yld".into());
        fs::create_dir(dir.path().join("folder.yld"))?;
        let a = Project {
            items: vec![drawable.clone(), drawable.clone()],
            ..Default::default()
        };
        let b = Project {
            items: vec![drawable],
            ..Default::default()
        };
        let left = dir.path().join("left.vcloth");
        let right = dir.path().join("right.vcloth");
        let report = dir.path().join("report.json");
        let projects = [
            ProjectInput {
                path: &left,
                project: &a,
            },
            ProjectInput {
                path: &right,
                project: &b,
            },
        ];
        let single = build_named(&projects[..1], &[])?;
        assert!(single.duplicates.is_empty());
        assert_eq!(single.projects[0].assets.len(), 3);
        assert!(write(&model, &projects).is_err());
        assert_eq!(fs::read(&model)?, b"model");
        let summary = write(&report, &projects)?;
        assert!(summary.contains("4 missing or unreadable"));
        assert!(summary.contains("4 export conflicts"));
        let missing = page(&projects, &[], ReportView::Missing, 1, 2)?;
        assert_eq!(missing["total"], 4);
        assert_eq!(missing["next_offset"], 3);
        assert_eq!(missing["assets"][0]["project_index"], 0);
        assert_eq!(missing["assets"][1]["project_index"], 1);
        assert!(missing["assets"][0]["error"].is_string());
        let assets = page(&projects, &[], ReportView::Assets, 0, 1)?;
        assert_eq!(assets["total"], 6);
        assert_eq!(assets["assets"][0]["bytes"], 5);
        let json: serde_json::Value = serde_json::from_slice(&fs::read(report)?)?;
        assert_eq!(json["projects"][0]["total_bytes"], 5);
        assert_eq!(json["projects"][0]["assets"].as_array().unwrap().len(), 3);
        assert_eq!(json["duplicates"][0]["kind"], "streamed_model_name");
        assert_eq!(
            json["duplicates"][0]["name"],
            "mp_f_freemode_01^jbib_009_u.ydd"
        );
        assert_eq!(json["duplicates"][1]["kind"], "slot_assignment");
        Ok(())
    }
}
