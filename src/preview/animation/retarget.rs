use super::*;
use crate::preview::Preview;
use serde::Deserialize;
use std::collections::BTreeSet;
use std::io::Write;

const MAPPING_LIMIT: u64 = 1024 * 1024;

type Expression = BTreeMap<(u16, usize, u8), u16>;

#[derive(Clone, Default)]
pub struct FacialRetarget {
    expressions: Vec<Expression>,
    channels: BTreeMap<u16, [Option<u16>; 3]>,
    extra_euler: BTreeMap<u16, Vec<u16>>,
    by_source: BTreeMap<u16, u16>,
    by_target: BTreeMap<u16, u16>,
    rig_names: BTreeMap<u16, String>,
}

#[derive(Deserialize)]
struct MappingFile {
    bindings: Vec<Binding>,
    #[serde(default)]
    rig_tags: Vec<RigTag>,
}

#[derive(Deserialize)]
struct RigTag {
    tag: u16,
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    source: u16,
    target: Option<u16>,
}

impl FacialRetarget {
    pub fn open(path: &Path) -> Result<Self> {
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("yed"))
        {
            return Self::dictionary(path);
        }
        let mut input = Vec::new();
        File::open(path)?
            .take(MAPPING_LIMIT + 1)
            .read_to_end(&mut input)?;
        ensure!(
            input.len() as u64 <= MAPPING_LIMIT,
            "Facial mapping exceeds 1 MiB"
        );
        Self::parse(&input)
    }

    // CodeWalker Expression.cs, Expression.BuildBoneTracksDict. A flagged
    // source points to the most recent unflagged target in this expression.
    fn dictionary(path: &Path) -> Result<Self> {
        let (file, header) = crate::preview::Resource::with_header(path)?;
        ensure!(
            header[4..8] == 25u32.to_le_bytes(),
            "Expected a Legacy version 25 YED"
        );
        let b = file.buffers();
        let mut map = Self::default();
        let mut remaining = 262144usize;
        for expression in b.list(0x30)? {
            let count = b.short(expression + 0x38)?;
            if count == 0 {
                continue;
            }
            remaining = remaining
                .checked_sub(count)
                .context("Too many YED tracks")?;
            let start = b.ptr(expression + 0x30)?;
            let mut bindings = Expression::new();
            let mut target = 0;
            for i in 0..count {
                let [lo, hi, track, flags] = b.read::<4>(start + i * 4)?;
                let tag = u16::from_le_bytes([lo, hi]);
                if flags & 128 == 0 {
                    target = tag;
                } else if tag != 0 && target != 0 && (24..=26).contains(&track) {
                    bindings.insert((tag, usize::from(track - 24), flags & 127), target);
                }
            }
            if !bindings.is_empty() {
                map.expressions.push(bindings);
            }
        }
        ensure!(
            !map.expressions.is_empty(),
            "No facial track bindings in this YED"
        );
        Ok(map)
    }

    // Keep each original expression so a different outfit can be checked again.
    pub fn choices(self, clip: &AnimationClip, view: &Preview) -> Result<Vec<Self>> {
        if self.expressions.len() <= 1 {
            self.for_clip(clip, view)?;
            return Ok(vec![self]);
        }
        let bones = view.bone_tags().map(|(tag, _)| tag).collect();
        let mut choices = Vec::new();
        for expression in self.expressions {
            let candidate = Self {
                expressions: vec![expression],
                ..Default::default()
            };
            let Ok((mapped, score)) = candidate.bind_expression(clip, &bones) else {
                continue;
            };
            choices.push((score, (mapped.channels, mapped.extra_euler), candidate));
        }
        ensure!(
            !choices.is_empty(),
            "No compatible facial expression in this YED"
        );
        // An explicit identity binding can resolve to the same output as a
        // default channel. Keep the strongest original expression in that case.
        choices.sort_by_key(|(score, ..)| std::cmp::Reverse(*score));
        let mut seen = std::collections::BTreeSet::new();
        Ok(choices
            .into_iter()
            .filter_map(|(_, key, map)| seen.insert(key).then_some(map))
            .collect())
    }

    fn bind_expression(&self, clip: &AnimationClip, bones: &BTreeSet<u16>) -> Result<(Self, usize)> {
        let mut best = BTreeMap::new();
        let mut ambiguous = false;
        for expression in &self.expressions {
            let mut matches = BTreeMap::new();
            for (&(source, channel, format), &target) in expression {
                if !bones.contains(&target) {
                    continue;
                }
                let index = TrackKind::FaceDisplacement as usize + channel;
                if clip.0.layers.iter().any(|layer| {
                    let anim = &layer.animation;
                    anim.tracks
                        .get(&source)
                        .is_some_and(|tracks| tracks[index].is_some())
                        && anim
                            .facial_formats
                            .get(&(source, channel))
                            .is_none_or(|&f| f == format)
                }) && let Some(previous) = matches.insert((source, channel), target)
                {
                    ensure!(previous == target, "Conflicting YED channel formats");
                }
            }
            if matches.len() > best.len() {
                best = matches;
                ambiguous = false;
            } else if matches.len() == best.len() && matches != best {
                ambiguous = true;
            }
        }
        ensure!(
            !best.is_empty(),
            "No YED facial tracks match the clip and rig"
        );
        ensure!(
            !ambiguous,
            "Multiple YED expressions match equally. Choose a JSON face map."
        );
        // Count matched source channels before collapsing multiple Euler inputs.
        let score = best.len();
        let mut resolved = Self::default();
        for &(source, channel) in best.keys() {
            resolved.channels.entry(source).or_insert([Some(source); 3])[channel] = None;
        }
        let mut occupied = std::collections::BTreeSet::new();
        for ((source, channel), target) in best {
            if !occupied.insert((target, channel)) {
                ensure!(
                    channel == 1,
                    "Multiple YED tracks target the same facial channel"
                );
                resolved.extra_euler.entry(target).or_default().push(source);
                continue;
            }
            resolved.channels.entry(target).or_insert([Some(target); 3])[channel] = Some(source);
        }
        Ok((resolved, score))
    }

    pub(super) fn sources_for(&self, bone: u16) -> [Option<u16>; 3] {
        self.channels
            .get(&bone)
            .copied()
            .unwrap_or_else(|| [self.source_for(bone); 3])
    }

    pub(super) fn extra_euler(&self, bone: u16) -> &[u16] {
        self.extra_euler.get(&bone).map_or(&[], Vec::as_slice)
    }

    pub fn template(clip: &AnimationClip, view: &Preview, path: &Path) -> Result<()> {
        let sources = clip.facial_source_tags();
        ensure!(!sources.is_empty(), "The clip has no facial tags");
        let rig = view
            .bone_tags()
            .filter(|(tag, _)| *tag != 0)
            .collect::<BTreeMap<_, _>>();
        let bones: Vec<_> = rig
            .iter()
            .map(|(tag, name)| serde_json::json!({ "tag": tag, "name": name }))
            .collect();
        ensure!(
            !bones.is_empty(),
            "The preview has no retargetable rig bones"
        );
        let document = serde_json::json!({
            "bindings": sources.iter().map(|source| serde_json::json!({
                "source": source,
                "target": rig.contains_key(source).then_some(source)
            })).collect::<Vec<_>>(),
            "source_tags": sources,
            "rig_tags": bones,
        });
        let dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut output = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(&mut output, &document)?;
        writeln!(output)?;
        crate::progress::begin_commit()?;
        output.persist_noclobber(path)?;
        Ok(())
    }

    fn parse(input: &[u8]) -> Result<Self> {
        let document: MappingFile =
            serde_json::from_slice(input).context("Invalid facial mapping JSON")?;
        ensure!(document.bindings.len() <= 4096, "Too many facial mappings");
        let mut seen = std::collections::BTreeSet::new();
        let mut mapping = Self::default();
        for RigTag { tag, name } in document.rig_tags {
            ensure!(
                mapping.rig_names.insert(tag, name).is_none(),
                "Duplicate template rig tag {tag}"
            );
        }
        for Binding { source, target } in document.bindings {
            ensure!(source != 0, "Facial mappings cannot use source tag 0");
            ensure!(seen.insert(source), "Duplicate facial source tag {source}");
            if let Some(target) = target {
                ensure!(target != 0, "Facial mappings cannot target the root tag 0");
                ensure!(
                    mapping.by_target.insert(target, source).is_none(),
                    "Duplicate facial rig tag {target}"
                );
                mapping.by_source.insert(source, target);
            }
        }
        Ok(mapping)
    }

    pub(super) fn source_for(&self, rig_tag: u16) -> Option<u16> {
        self.by_target.get(&rig_tag).copied().or_else(|| {
            // A moved track must not also animate its original tag.
            (!self.by_source.contains_key(&rig_tag)).then_some(rig_tag)
        })
    }

    pub(in crate::preview) fn for_clip(
        &self,
        clip: &AnimationClip,
        view: &Preview,
    ) -> Result<Self> {
        if !self.expressions.is_empty() {
            let bones = view.bone_tags().map(|(tag, _)| tag).collect();
            return self.bind_expression(clip, &bones).map(|(map, _)| map);
        }
        let sources = clip.facial_source_tags();
        self.resolve(&sources, view.bone_tags())
    }

    fn resolve<'a>(
        &self,
        sources: &[u16],
        rig: impl Iterator<Item = (u16, &'a str)>,
    ) -> Result<Self> {
        let mut bones = std::collections::BTreeSet::new();
        let mut names = BTreeMap::new();
        for (tag, name) in rig.filter(|(tag, _)| *tag != 0) {
            bones.insert(tag);
            if !name.trim().is_empty() {
                // Several outfit layers can share the same rig.
                names
                    .entry(name.trim().to_ascii_lowercase())
                    .and_modify(|known| {
                        if *known != Some(tag) {
                            *known = None
                        }
                    })
                    .or_insert(Some(tag));
            }
        }
        let mut applicable = Self::default();
        for (&source, &target) in &self.by_source {
            if sources.binary_search(&source).is_err() {
                continue;
            }
            // Explicit numeric targets win. A changed rig may retain the same bone names.
            let target = if bones.contains(&target) {
                target
            } else {
                self.rig_names.get(&target)
                    .and_then(|name| names.get(&name.trim().to_ascii_lowercase()))
                    .copied().flatten()
                    .with_context(|| format!("Rig tag {target} for facial source {source} is missing and has no unique bone name match"))?
            };
            ensure!(
                applicable.by_target.insert(target, source).is_none(),
                "Multiple facial sources resolve to rig tag {target}"
            );
            applicable.by_source.insert(source, target);
        }
        ensure!(
            !applicable.by_source.is_empty(),
            "Fill a target for at least one facial source tag used by the selected clip"
        );
        Ok(applicable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_rank_identity_and_combined_euler_inputs_by_matched_channels() -> Result<()> {
        let mut view = crate::preview::rig::weighted_fixture();
        view.rigs[0].edit_fixture().bones[0].tag = 20;
        let library = AnimationLibrary::parse(
            r#"<ClipDictionary><Animations><Item>
              <Hash>face</Hash><FrameCount value="1"/><SequenceFrameLimit value="1"/><Duration value="0"/>
              <BoneIds>
                <Item><BoneId value="10"/><Track value="25"/></Item>
                <Item><BoneId value="11"/><Track value="25"/></Item>
                <Item><BoneId value="20"/><Track value="24"/></Item>
                <Item><BoneId value="20"/><Track value="25"/></Item>
              </BoneIds>
              <Sequences><Item><SequenceData>
                <Item><Channels><Item><Type value="StaticVector3"/><Value x="1" y="0" z="0"/></Item></Channels></Item>
                <Item><Channels><Item><Type value="StaticVector3"/><Value x="2" y="0" z="0"/></Item></Channels></Item>
                <Item><Channels><Item><Type value="StaticFloat"/><Value value="20"/></Item></Channels></Item>
                <Item><Channels><Item><Type value="StaticVector3"/><Value x="3" y="0" z="0"/></Item></Channels></Item>
              </SequenceData></Item></Sequences>
            </Item></Animations></ClipDictionary>"#,
        )?;
        let weak = Expression::from([((10, 1, 0), 20)]);
        for strong in [
            Expression::from([((20, 0, 0), 20), ((20, 1, 0), 20)]),
            Expression::from([((10, 1, 0), 20), ((11, 1, 0), 20)]),
            Expression::from([((10, 1, 0), 20), ((20, 0, 0), 20)]),
        ] {
            let map = FacialRetarget {
                expressions: vec![weak.clone(), strong.clone()],
                ..Default::default()
            };
            let choices = map.choices(&library.clips()[0], &view)?;
            assert_eq!(choices[0].expressions[0], strong);
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires local Legacy ambient YED, base facial YCD, freemode head and reference bindings"]
    fn native_ambient_face() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var("VCLOTH_FACE_FIXTURES")?);
        let map = FacialRetarget::open(&root.join("ambient.yed"))?;
        let rows: Vec<serde_json::Value> =
            serde_json::from_slice(&std::fs::read(root.join("ambient-bindings.json"))?)?;
        let expected = rows
            .iter()
            .filter_map(|row| {
                let channel = row["channel"].as_u64()?;
                (24..=26).contains(&channel).then(|| {
                    (
                        (
                            row["bone"].as_u64().unwrap() as u16,
                            (channel - 24) as usize,
                            row["flags"].as_u64().unwrap() as u8,
                        ),
                        row["target"].as_u64().unwrap() as u16,
                    )
                })
            })
            .collect::<std::collections::BTreeSet<_>>();
        let actual = map
            .expressions
            .iter()
            .flatten()
            .map(|(&key, &target)| (key, target))
            .collect::<std::collections::BTreeSet<_>>();
        assert!(!expected.is_empty());
        assert_eq!(actual, expected);
        eprintln!("{} bindings agree with CodeWalker", actual.len());
        let view = Preview::load(&root.join("base-head.ydd"), None)?;
        let library = AnimationLibrary::open(&root.join("base-face.ycd"))?;
        eprintln!(
            "{} bones, {} weighted vertices, {} clips",
            view.bone_tags().count(),
            view.rig_stats().posed_vertices,
            library.clips().len()
        );
        let mut count = 0;
        let mut most_moved = 0;
        for clip in library.clips() {
            let Ok(choices) = map.clone().choices(clip, &view) else {
                continue;
            };
            let applied = view.retarget_facial_clip(clip, &choices[0])?;
            if view.animation_matches(&applied) > 0 {
                count += 1;
            }
            let rig = &view.rigs[0];
            let direct = rig.skin_matrices(&rig.globals_with_clip(0., Some(clip), 0.5, false));
            let matrices =
                rig.skin_matrices(&rig.globals_with_clip(0., Some(&applied), 0.5, false));
            let mut moved = 0;
            for (vertex, skin) in view.vertices.iter().zip(&view.skin) {
                let Some(skin) = skin else { continue };
                if skin.rig != Some(0) || !skin.mapped(&view.rigs) {
                    continue;
                }
                let point = Vec3::new(vertex[0], vertex[1], vertex[2]);
                let (posed, _) = skin.transform(&matrices, point, Vec3::Y);
                ensure!(posed.is_finite(), "Nonfinite facial vertex");
                let (unmapped, _) = skin.transform(&direct, point, Vec3::Y);
                moved += usize::from(posed.distance(unmapped) > 1e-5);
            }
            most_moved = most_moved.max(moved);
        }
        eprintln!("{count} matched clips, up to {most_moved} moved vertices");
        assert_eq!(count, library.clips().len());
        ensure!(most_moved > 0, "No native facial deformation");
        Ok(())
    }

    #[test]
    fn mapping_rejects_ambiguous_entries_and_ignores_unfilled_rows() -> Result<()> {
        let mapping = FacialRetarget::parse(
            br#"{
            "bindings": [{"source": 10, "target": 20}, {"source": 30, "target": null}],
            "source_tags": [10, 30],
            "rig_tags": [{"tag": 20, "name": "Head"}]
        }"#,
        )?;
        assert_eq!(mapping.source_for(20), Some(10));
        assert_eq!(mapping.source_for(10), None);
        assert_eq!(mapping.source_for(30), Some(30));
        assert!(FacialRetarget::parse(br#"{"bindings":[{"source": 10, "target": 0}]}"#).is_err());
        assert!(
            FacialRetarget::parse(
                br#"{"bindings":[{"source": 10, "target": 20}, {"source": 10, "target": 21}]}"#
            )
            .is_err()
        );
        assert!(
            FacialRetarget::parse(
                br#"{"bindings":[{"source": 10, "target": 20}, {"source": 11, "target": 20}]}"#
            )
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn changed_rig_matches_unique_names_and_respects_manual_tags() -> Result<()> {
        let map = FacialRetarget::parse(
            br#"{
            "bindings":[{"source":10,"target":20},{"source":11,"target":21}],
            "rig_tags":[{"tag":20,"name":"Jaw"},{"tag":21,"name":"Brow"}]
        }"#,
        )?;
        let resolved = map.resolve(
            &[10, 11],
            [(30, "JAW"), (30, "Jaw"), (21, "Manual"), (40, "Brow")].into_iter(),
        )?;
        assert_eq!(resolved.source_for(30), Some(10));
        assert_eq!(resolved.source_for(21), Some(11));
        assert_eq!(resolved.source_for(40), Some(40));
        assert!(
            map.resolve(&[10], [(30, "Jaw"), (31, "jaw")].into_iter())
                .is_err()
        );
        assert!(map.resolve(&[10], [(0, "Jaw")].into_iter()).is_err());
        assert!(map.resolve(&[10, 11], [(21, "Jaw")].into_iter()).is_err());
        Ok(())
    }

    #[test]
    fn remaps_facial_channels_without_moving_the_source_skeletal_track() -> Result<()> {
        let xml = r#"<ClipDictionary><Animations><Item>
          <Hash>face</Hash><FrameCount value="1"/><SequenceFrameLimit value="1"/><Duration value="0"/>
          <BoneIds>
            <Item><BoneId value="10"/><Track value="0"/></Item>
            <Item><BoneId value="10"/><Track value="24"/></Item>
          </BoneIds>
          <Sequences><Item><SequenceData>
            <Item><Channels><Item><Type value="StaticVector3"/><Value x="1" y="2" z="3"/></Item></Channels></Item>
            <Item><Channels><Item><Type value="StaticFloat"/><Value value="20"/></Item></Channels></Item>
          </SequenceData></Item></Sequences>
        </Item></Animations></ClipDictionary>"#;
        let library = AnimationLibrary::parse(xml)?;
        let clip = &library.clips()[0];
        let mapping = FacialRetarget::parse(br#"{"bindings":[{"source": 10, "target": 20}]}"#)?;
        let mapped = clip.with_facial_retarget(mapping);
        assert!(mapped.contains(10));
        assert!(mapped.contains(20));
        assert_eq!(
            mapped.sample(10, 0.).translation,
            Some(Vec3::new(1., 2., 3.))
        );
        assert_eq!(mapped.sample(10, 0.).face_displacement, None);
        assert_eq!(mapped.sample(20, 0.).translation, None);
        assert!((mapped.sample(20, 0.).face_displacement.unwrap() - 0.1).abs() < 1e-6);
        assert!(!clip.contains(20));
        assert!(clip.sample(10, 0.).face_displacement.is_some());
        assert!(mapped.sample(20, 0.).face_rotation.is_none());
        Ok(())
    }

    #[test]
    #[ignore = "Set VCLOTH_FACIAL_YCD_SAMPLE to an owned Legacy facial YCD and VCLOTH_RIG_SAMPLE to a compatible rigged garment"]
    fn native_expression_retargets_to_weighted_mesh() -> Result<()> {
        let clip_path = std::path::PathBuf::from(std::env::var("VCLOTH_FACIAL_YCD_SAMPLE")?);
        let rig_path = std::path::PathBuf::from(std::env::var("VCLOTH_RIG_SAMPLE")?);
        let library = AnimationLibrary::open(&clip_path)?;
        let mut view = Preview::load(&rig_path, None)?;
        let head_tag = view
            .bone_tags()
            .find_map(|(tag, name)| (name == "SKEL_Head").then_some(tag))
            .context("Missing head bone")?;
        let (clip, source, time) = library
            .clips()
            .iter()
            .find_map(|clip| {
                clip.facial_source_tags()
                    .into_iter()
                    .filter(|&tag| tag != head_tag)
                    .find_map(|tag| {
                        let start = clip.sample(tag, 0.);
                        [0.25, 0.5, 0.75]
                            .into_iter()
                            .find(|&t| {
                                let pose = clip.sample(tag, t);
                                pose.face_rotation != start.face_rotation
                                    || pose.face_displacement != start.face_displacement
                            })
                            .map(|time| (clip, tag, time))
                    })
            })
            .context("Missing changing native facial track")?;
        let root = tempfile::tempdir()?;
        let path = root.path().join("face_mapping.json");
        FacialRetarget::template(clip, &view, &path)?;
        let template = FacialRetarget::open(&path)?;
        let matched = clip
            .facial_source_tags()
            .into_iter()
            .filter(|&tag| tag != 0 && view.bone_tags().any(|(bone, _)| bone == tag))
            .map(|tag| (tag, tag))
            .collect::<BTreeMap<_, _>>();
        assert_eq!(template.by_source, matched);
        assert_eq!(
            view.retarget_facial_clip(clip, &template).is_ok(),
            !matched.is_empty()
        );
        assert!(FacialRetarget::template(clip, &view, &path).is_err());
        let missing = FacialRetarget::parse(
            format!(r#"{{"bindings":[{{"source":{source},"target":65535}}]}}"#).as_bytes(),
        )?;
        assert!(view.retarget_facial_clip(clip, &missing).is_err());
        let mapping = FacialRetarget::parse(format!(r#"{{"bindings":[{{"source":{source},"target":{head_tag}}},{{"source":65535,"target":65534}}]}}"#).as_bytes())?;
        let mapped = view.retarget_facial_clip(clip, &mapping)?;
        assert!(mapped.contains(head_tag));
        assert!(view.animation_matches(&mapped) > 0);
        view.set_texture(image::RgbaImage::from_pixel(1, 1, image::Rgba([255; 4])));
        view.animation = Some(mapped);
        view.pose_phase = Some(0.);
        let start = view.render(0., 0., 0.75, 160, 160);
        view.pose_phase = Some(time);
        let animated = view.render(0., 0., 0.75, 160, 160);
        assert!(
            start != animated,
            "Facial retarget did not deform the weighted garment"
        );
        assert!(
            animated
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[3] != 0)
        );
        println!(
            "{}: retargeted facial tag {source} to head tag {head_tag}",
            clip.name()
        );
        Ok(())
    }
}
