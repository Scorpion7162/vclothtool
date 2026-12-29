use anyhow::{Context, Result, ensure};
use glam::{EulerRot, Quat, Vec3};
use roxmltree::Node;
use std::{collections::BTreeMap, fs::File, io::Read, path::Path, sync::Arc};

mod native;
mod retarget;
#[cfg(test)]
mod yed_tests;
pub use retarget::FacialRetarget;

const XML_LIMIT: u64 = 32 * 1024 * 1024;

#[derive(Clone)]
pub struct AnimationLibrary {
    clips: Vec<AnimationClip>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FittingPose {
    Crouch,
    Sit,
    CrouchedIdle,
    SeatedIdle,
    ReachForward,
    ReachOverhead,
    TorsoTwist,
}

impl FittingPose {
    pub fn upper_body(self) -> bool {
        matches!(self, Self::ReachForward | Self::ReachOverhead | Self::TorsoTwist)
    }

    pub fn idle(self) -> bool {
        matches!(self, Self::CrouchedIdle | Self::SeatedIdle)
    }

    pub fn seated(self) -> bool {
        matches!(self, Self::Sit | Self::SeatedIdle)
    }
}

#[derive(Clone)]
pub struct AnimationClip(Arc<Clip>, Option<Arc<FacialRetarget>>, Option<FittingPose>);

struct Clip {
    name: String,
    duration: f32,
    layers: Vec<Layer>,
}

struct Layer {
    animation: Arc<Animation>,
    start: f32,
    end: f32,
    rate: f32,
}

struct Animation {
    frame_count: usize,
    sequence_limit: usize,
    duration: f32,
    facial_formats: BTreeMap<(u16, usize), u8>,
    tracks: BTreeMap<u16, [Option<usize>; TrackKind::COUNT]>,
    sequences: Vec<Vec<Option<Track>>>,
}

#[derive(Clone, Copy)]
enum TrackKind {
    Translation,
    Rotation,
    Scale,
    RootTranslation,
    RootRotation,
    FaceDisplacement,
    FaceEuler,
    FaceRotation,
    UvRow0,
    UvRow1,
}

impl TrackKind {
    const COUNT: usize = Self::UvRow1 as usize + 1;

    fn is_uv(self) -> bool {
        matches!(self, Self::UvRow0 | Self::UvRow1)
    }

    fn read(tag: u16, id: usize) -> Option<Self> {
        match (tag, id) {
            (_, 0) => Some(Self::Translation),
            (_, 1) => Some(Self::Rotation),
            (_, 2) => Some(Self::Scale),
            (0, 5) => Some(Self::RootTranslation),
            (0, 6) => Some(Self::RootRotation),
            (_, 17) => Some(Self::UvRow0),
            (_, 18) => Some(Self::UvRow1),
            (1.., 24) => Some(Self::FaceDisplacement),
            (1.., 25) => Some(Self::FaceEuler),
            (1.., 26) => Some(Self::FaceRotation),
            _ => None,
        }
    }

    fn width(self) -> usize {
        match self {
            Self::Rotation | Self::RootRotation | Self::FaceRotation => 4,
            Self::FaceDisplacement => 1,
            _ => 3,
        }
    }
}

struct Track {
    values: Vec<Channel>,
    missing_quaternion_component: Option<usize>,
}

enum Channel {
    Constant(f32),
    Samples(Vec<f32>),
    Indexed {
        values: Vec<f32>,
        frames: Vec<usize>,
    },
}

impl Channel {
    fn at(&self, frame: usize) -> f32 {
        match self {
            Self::Constant(value) => *value,
            Self::Samples(values) => values[frame % values.len()],
            Self::Indexed { values, frames } => values[frames[frame % frames.len()]],
        }
    }
}

#[derive(Default)]
pub(super) struct BoneTransform {
    pub(super) translation: Option<Vec3>,
    pub(super) rotation: Option<Quat>,
    pub(super) scale: Option<Vec3>,
    pub(super) face_displacement: Option<f32>,
    pub(super) face_rotation: Option<Quat>,
    pub(super) root_translation: Option<Vec3>,
    pub(super) root_rotation: Option<Quat>,
}

fn child<'a, 'input>(node: Node<'a, 'input>, name: &str) -> Option<Node<'a, 'input>> {
    node.children().find(|n| n.has_tag_name(name))
}

fn items<'a, 'input>(node: Node<'a, 'input>, name: &str) -> impl Iterator<Item = Node<'a, 'input>> {
    child(node, name)
        .into_iter()
        .flat_map(|n| n.children())
        .filter(|n| n.has_tag_name("Item"))
}

fn text<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    child(node, name)
        .and_then(|n| n.text())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn value<'a>(node: Node<'a, '_>, name: &str) -> Result<&'a str> {
    child(node, name)
        .and_then(|n| n.attribute("value"))
        .with_context(|| format!("Missing {name} value"))
}

fn float(token: &str) -> Result<f32> {
    let number: f32 = token.parse()?;
    ensure!(
        number.is_finite() && number.abs() <= 1e8,
        "Invalid animation value"
    );
    Ok(number)
}

fn list<'a>(node: Node<'a, '_>, name: &str) -> impl Iterator<Item = &'a str> {
    text(node, name)
        .unwrap_or("")
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
}

impl Track {
    fn read(node: Node<'_, '_>, track: TrackKind) -> Result<Self> {
        let width = track.width();
        let mut values = Vec::with_capacity(width);
        let mut missing_quaternion_component = None;
        for channel in items(node, "Channels") {
            let kind = value(channel, "Type")?;
            match kind {
                "StaticVector3" | "StaticQuaternion" => {
                    let vector = child(channel, "Value").context("Missing static channel value")?;
                    let components: &[&str] = if kind == "StaticVector3" {
                        &["x", "y", "z"]
                    } else {
                        &["x", "y", "z", "w"]
                    };
                    for &component in components {
                        values.push(Channel::Constant(float(
                            vector
                                .attribute(component)
                                .context("Missing channel component")?,
                        )?));
                    }
                }
                "StaticFloat" => values.push(Channel::Constant(float(value(channel, "Value")?)?)),
                "RawFloat" | "QuantizeFloat" | "LinearFloat" | "IndirectQuantizeFloat" => {
                    let samples = list(channel, "Values")
                        .map(float)
                        .collect::<Result<Vec<_>>>()?;
                    if kind == "IndirectQuantizeFloat" {
                        let frames = list(channel, "Frames")
                            .map(str::parse)
                            .collect::<std::result::Result<Vec<usize>, _>>()?;
                        if frames.is_empty() {
                            values.push(Channel::Constant(float(value(channel, "Offset")?)?));
                        } else {
                            ensure!(
                                frames.iter().all(|&i| i < samples.len()),
                                "Invalid indirect channel sample index"
                            );
                            values.push(Channel::Indexed {
                                values: samples,
                                frames,
                            });
                        }
                    } else if samples.is_empty() {
                        let offset = value(channel, "Offset").map_or(Ok(0.), float)?;
                        values.push(Channel::Constant(offset));
                    } else {
                        values.push(Channel::Samples(samples));
                    }
                }
                "CachedQuaternion1" | "CachedQuaternion2" => {
                    let missing = value(channel, "QuatIndex")?.parse::<usize>()?;
                    ensure!(
                        width == 4
                            && missing < 4
                            && missing_quaternion_component.replace(missing).is_none(),
                        "Invalid cached quaternion channel"
                    );
                }
                _ => anyhow::bail!("Unsupported CodeWalker animation channel {kind}"),
            }
        }
        if missing_quaternion_component.is_some() {
            ensure!(
                (3..=4).contains(&values.len()),
                "Invalid cached quaternion width"
            );
            if values.len() == 4 {
                missing_quaternion_component = None;
            }
        } else {
            ensure!(
                values.len() == width || (track.is_uv() && values.len() == 4),
                "Invalid animation channel width"
            );
            values.truncate(width);
        }
        Ok(Self {
            values,
            missing_quaternion_component,
        })
    }

    fn at(&self, frame: usize) -> [f32; 4] {
        let mut value = [0.; 4];
        for (scalar, channel) in value.iter_mut().zip(&self.values) {
            *scalar = channel.at(frame);
        }
        if let Some(missing) = self.missing_quaternion_component {
            let length = Vec3::new(value[0], value[1], value[2]).length_squared();
            value.copy_within(missing..3, missing + 1);
            value[missing] = (1. - length).max(0.).sqrt();
        }
        value
    }
}

impl Animation {
    fn read(node: Node<'_, '_>) -> Result<Self> {
        let frame_count = value(node, "FrameCount")?.parse::<usize>()?;
        let sequence_limit = value(node, "SequenceFrameLimit")?.parse::<usize>()?;
        let duration = float(value(node, "Duration")?)?;
        ensure!(
            (1..=65535).contains(&frame_count)
                && (1..=65535).contains(&sequence_limit)
                && duration >= 0.,
            "Invalid animation timing"
        );
        ensure!(
            duration > 0. || frame_count == 1,
            "Multi-frame animation has no duration"
        );
        let mut tracks = BTreeMap::<u16, [Option<usize>; TrackKind::COUNT]>::new();
        let order = items(node, "BoneIds")
            .enumerate()
            .map(|(i, n)| {
                let id: u16 = value(n, "BoneId")?.parse()?;
                let kind = TrackKind::read(id, value(n, "Track")?.parse()?);
                if let Some(kind) = kind {
                    tracks.entry(id).or_default()[kind as usize] = Some(i);
                }
                Ok(kind)
            })
            .collect::<Result<Vec<_>>>()?;
        let mut sequences = Vec::new();
        if !tracks.is_empty() {
            for sequence in items(node, "Sequences") {
                let entries: Vec<_> = items(sequence, "SequenceData").collect();
                ensure!(
                    entries.len() == order.len(),
                    "Animation sequence does not align with BoneIds"
                );
                sequences.push(
                    entries
                        .into_iter()
                        .zip(&order)
                        .map(|(data, &kind)| kind.map(|kind| Track::read(data, kind)).transpose())
                        .collect::<Result<Vec<_>>>()?,
                );
            }
            ensure!(
                sequences.len() >= (frame_count - 1).div_ceil(sequence_limit).max(1),
                "Animation has missing frame sequences"
            );
        }
        Ok(Self {
            frame_count,
            sequence_limit,
            duration,
            facial_formats: BTreeMap::new(),
            tracks,
            sequences,
        })
    }

    fn samples(&self, index: usize, time: f32) -> ([f32; 4], [f32; 4], f32) {
        let frame = if self.duration > 0. {
            time.clamp(0., self.duration) / self.duration * (self.frame_count - 1) as f32
        } else {
            0.
        };
        let first = frame.floor() as usize;
        // An exact final boundary can live in the previous sequence's overlap sample.
        let sequence = (first / self.sequence_limit).min(self.sequences.len() - 1);
        let local = first - sequence * self.sequence_limit;
        let track = self.sequences[sequence][index].as_ref().unwrap();
        // YCD sequences include a boundary sample for interpolation into the next block.
        (track.at(local), track.at(local + 1), frame.fract())
    }

    fn sample(
        &self,
        bone: u16,
        face_tags: [Option<u16>; 3],
        extra_euler: &[u16],
        time: f32,
        out: &mut BoneTransform,
    ) {
        // Most clips use the same tag for all skeletal and facial channels.
        // Keep the borrowed row, including a miss, for all four lookups.
        let track = self.tracks.get(&bone);
        if track.is_none() && face_tags == [Some(bone); 3] && extra_euler.is_empty() {
            return;
        }
        let vector = |index| {
            let (a, b, mix) = self.samples(index, time);
            Vec3::new(a[0], a[1], a[2]).lerp(Vec3::new(b[0], b[1], b[2]), mix)
        };
        let quaternion = |index| {
            let (a, b, mix) = self.samples(index, time);
            let quat = |value| {
                let q = Quat::from_array(value);
                (q.length_squared() > 1e-8).then(|| q.normalize())
            };
            quat(a).map(|a| a.lerp(quat(b).unwrap_or(a), mix))
        };
        let index = |kind: TrackKind| track?[kind as usize];
        if let Some(value) = index(TrackKind::Translation).map(vector) {
            out.translation = Some(value);
        }
        if let Some(value) = index(TrackKind::Rotation).and_then(quaternion) {
            out.rotation = Some(value);
        }
        if let Some(scale) = index(TrackKind::Scale).map(vector)
            && scale.abs().min_element() > 1e-6
        {
            out.scale = Some(scale);
        }
        if let Some(value) = index(TrackKind::RootTranslation).map(vector) {
            out.root_translation = Some(out.root_translation.unwrap_or(Vec3::ZERO) + value);
        }
        if let Some(value) = index(TrackKind::RootRotation).and_then(quaternion) {
            out.root_rotation = Some(out.root_rotation.unwrap_or(Quat::IDENTITY) * value);
        }
        let face_index = |kind: TrackKind| {
            let tag = face_tags[kind as usize - TrackKind::FaceDisplacement as usize]?;
            if tag == bone {
                index(kind)
            } else {
                self.tracks.get(&tag)?[kind as usize]
            }
        };
        // Apply CodeWalker's preview conventions for directly mapped facial channels.
        if let Some(value) = face_index(TrackKind::FaceDisplacement).map(vector) {
            out.face_displacement = Some(value.x * 0.005);
        }
        // Ambient YED can drive a single joint with several Euler controls.
        // Approximate the combined input in angle space before converting to
        // a quaternion. This does not evaluate arbitrary expression bytecode.
        let euler = face_index(TrackKind::FaceEuler)
            .into_iter()
            .chain(
                extra_euler
                    .iter()
                    .filter_map(|tag| self.tracks.get(tag)?[TrackKind::FaceEuler as usize]),
            )
            .map(vector)
            .reduce(|a, b| a + b);
        if let Some(value) = euler {
            let angles = value * (-std::f32::consts::PI / 10.);
            out.face_rotation = Some(Quat::from_euler(
                EulerRot::YXZ,
                angles.z,
                angles.y,
                angles.x,
            ));
        }
        if let Some(value) = face_index(TrackKind::FaceRotation).and_then(quaternion) {
            out.face_rotation = Some(value);
        }
    }
}

impl AnimationClip {
    fn new(clip: Clip) -> Self {
        Self(Arc::new(clip), None, None)
    }

    fn from_animation(name: String, animation: Arc<Animation>) -> Self {
        let duration = animation.duration;
        Self::new(Clip {
            name,
            duration,
            layers: vec![Layer {
                animation,
                start: 0.,
                end: duration,
                rate: 1.,
            }],
        })
    }

    fn facial_tags_for(&self, bone: u16) -> [Option<u16>; 3] {
        self.1
            .as_ref()
            .map_or([Some(bone); 3], |mapping| mapping.sources_for(bone))
    }

    pub(super) fn with_facial_retarget(&self, mapping: FacialRetarget) -> Self {
        Self(Arc::clone(&self.0), Some(Arc::new(mapping)), self.2)
    }

    pub fn fitting_pose(&self) -> Option<FittingPose> {
        self.2
    }

    pub fn name(&self) -> &str {
        &self.0.name
    }

    pub fn duration(&self) -> f32 {
        self.0.duration
    }

    // Include the end of non-looping clips. Bound work for long imported sequences.
    pub(crate) fn clipping_intervals(&self) -> usize {
        let mut rate = 30.0_f32;
        for layer in &self.0.layers {
            let a = &layer.animation;
            if a.duration > 0.0 {
                rate = rate
                    .max((a.frame_count.saturating_sub(1) as f32 / a.duration) * layer.rate.abs());
            }
        }
        // Every quick-scan phase must also occur on the detailed timeline.
        ((self.duration() * rate * 2.).ceil() as usize)
            .clamp(48, 240)
            .next_multiple_of(24)
    }

    pub fn has_root_motion(&self) -> bool {
        self.0.layers.iter().any(|layer| {
            layer.animation.tracks.get(&0).is_some_and(|tracks| {
                tracks[TrackKind::RootTranslation as usize].is_some()
                    || tracks[TrackKind::RootRotation as usize].is_some()
            })
        })
    }

    pub fn has_facial_tracks(&self) -> bool {
        self.0
            .layers
            .iter()
            .any(|layer| layer.animation.tracks.values().any(has_facial_indices))
    }

    pub fn facial_source_tags(&self) -> Vec<u16> {
        let mut tags = Vec::new();
        for layer in &self.0.layers {
            tags.extend(
                layer
                    .animation
                    .tracks
                    .iter()
                    .filter_map(|(&tag, indices)| has_facial_indices(indices).then_some(tag)),
            );
        }
        tags.sort_unstable();
        tags.dedup();
        tags
    }

    pub fn uv_targets(&self) -> Vec<u16> {
        let mut targets = Vec::new();
        for layer in &self.0.layers {
            targets.extend(layer.animation.tracks.iter().filter_map(|(&tag, indices)| {
                uv_indices(indices)
                    .into_iter()
                    .any(|value| value.is_some())
                    .then_some(tag)
            }));
        }
        targets.sort_unstable();
        targets.dedup();
        targets
    }

    pub fn has_uv_tracks(&self) -> bool {
        self.0.layers.iter().any(|layer| {
            layer
                .animation
                .tracks
                .values()
                .any(|indices| uv_indices(indices).into_iter().any(|value| value.is_some()))
        })
    }

    #[cfg(test)]
    pub(super) fn uv_rows(&self, phase: f32) -> Option<[Vec3; 2]> {
        let targets = self.uv_targets();
        let [target] = targets.as_slice() else {
            return None;
        };
        Some(self.uv_rows_for(*target, phase))
    }

    pub(super) fn uv_rows_for(&self, target: u16, phase: f32) -> [Vec3; 2] {
        let time = phase.clamp(0., 1.) * self.duration();
        let mut rows = [Vec3::X, Vec3::Y];
        for layer in &self.0.layers {
            let Some(indices) = layer.animation.tracks.get(&target) else {
                continue;
            };
            for (row, index) in rows.iter_mut().zip(uv_indices(indices)) {
                if let Some(index) = index {
                    let (a, b, mix) = layer.animation.samples(index, layer.time_at(time));
                    *row = Vec3::new(a[0], a[1], a[2]).lerp(Vec3::new(b[0], b[1], b[2]), mix);
                }
            }
        }
        rows
    }

    pub(super) fn contains(&self, bone: u16) -> bool {
        let face_tags = self.facial_tags_for(bone);
        self.0.layers.iter().any(|layer| {
            let tracks = &layer.animation.tracks;
            let direct = tracks.get(&bone);
            direct.is_some_and(|indices| {
                indices[..TrackKind::FaceDisplacement as usize]
                    .iter()
                    .any(Option::is_some)
            }) || face_tags.iter().enumerate().any(|(channel, tag)| {
                tag.and_then(|id| if id == bone { direct } else { tracks.get(&id) }).is_some_and(|indices| {
                    indices[TrackKind::FaceDisplacement as usize + channel].is_some()
                })
            })
        })
    }

    pub(super) fn sample(&self, bone: u16, phase: f32) -> BoneTransform {
        let time = phase.clamp(0., 1.) * self.duration();
        let mut transform = BoneTransform::default();
        let face_tags = self.facial_tags_for(bone);
        let extra = self
            .1
            .as_ref()
            .map_or(&[][..], |mapping| mapping.extra_euler(bone));
        for layer in &self.0.layers {
            layer
                .animation
                .sample(bone, face_tags, extra, layer.time_at(time), &mut transform);
        }
        transform
    }
}

fn has_facial_indices(indices: &[Option<usize>; TrackKind::COUNT]) -> bool {
    indices[TrackKind::FaceDisplacement as usize..TrackKind::UvRow0 as usize]
        .iter()
        .any(Option::is_some)
}

fn uv_indices(indices: &[Option<usize>; TrackKind::COUNT]) -> [Option<usize>; 2] {
    [
        indices[TrackKind::UvRow0 as usize],
        indices[TrackKind::UvRow1 as usize],
    ]
}

impl Layer {
    fn time_at(&self, time: f32) -> f32 {
        let span = self.end - self.start;
        let elapsed = time * self.rate;
        if span == 0. {
            self.start
        } else if (elapsed - span).abs() <= span * f32::EPSILON {
            self.end
        } else {
            self.start + elapsed.rem_euclid(span)
        }
    }
}

fn layer(node: Node<'_, '_>, anims: &BTreeMap<String, Arc<Animation>>) -> Result<Layer> {
    let hash = text(node, "AnimationHash")
        .context("Missing clip animation reference")?
        .to_ascii_lowercase();
    let animation = anims
        .get(&hash)
        .with_context(|| format!("Unknown clip animation {hash}"))?
        .clone();
    let start = float(value(node, "StartTime")?)?;
    let end = float(value(node, "EndTime")?)?;
    let rate = float(value(node, "Rate")?)?;
    ensure!(
        start >= 0. && start <= end && end <= animation.duration + 0.01 && rate > 0.,
        "Invalid clip playback range"
    );
    Ok(Layer {
        animation,
        start,
        end,
        rate,
    })
}

impl AnimationLibrary {
    pub(crate) fn generic_run(female: bool) -> Result<(Self, usize)> {
        Ok(Self::bundled_library(female)?.clone())
    }

    // Keep one embedded copy shared by playback and preset export across codegen units.
    #[inline(never)]
    pub(crate) fn bundled_bytes(female: bool) -> &'static [u8] {
        static DICTIONARIES: [&[u8]; 2] = [
            include_bytes!("../../assets/motion/move_m@generic.ycd"),
            include_bytes!("../../assets/motion/move_f@generic.ycd"),
        ];
        DICTIONARIES[female as usize]
    }

    pub(crate) fn bundled_library(female: bool) -> Result<&'static (Self, usize)> {
        use std::sync::OnceLock;
        static RUNS: [OnceLock<(AnimationLibrary, usize)>; 2] = [const { OnceLock::new() }; 2];
        let cached = &RUNS[female as usize];
        if let Some(run) = cached.get() {
            return Ok(run);
        }
        let bytes = Self::bundled_bytes(female);
        let library = Self::from_dictionary(bytes)?;
        let index = library
            .clips
            .iter()
            .position(|clip| clip.name() == "run_up")
            .context("Missing run_up in the bundled movement dictionary")?;
        Ok(cached.get_or_init(|| (library, index)))
    }

    pub(crate) fn from_dictionary(bytes: &[u8]) -> Result<Self> {
        if bytes.starts_with(b"RSC7") {
            ensure!(bytes.len() >= 16, "Truncated YCD header");
            return native::parse(super::Resource::decode_audit(
                &bytes[16..],
                bytes[..16].try_into()?,
                "ycd",
            )?);
        }
        ensure!(
            bytes.len() as u64 <= XML_LIMIT,
            "Animation XML exceeds 32 MiB"
        );
        Self::parse(std::str::from_utf8(bytes)?)
    }

    pub fn open(path: &Path) -> Result<Self> {
        let mut file = File::open(path)?;
        let mut signature = [0; 4];
        file.read_exact(&mut signature)?;
        if &signature == b"RSC7" {
            return native::parse(super::Resource::with_header(path)?);
        }
        let mut xml = String::new();
        File::open(path)?
            .take(XML_LIMIT + 1)
            .read_to_string(&mut xml)?;
        ensure!(
            xml.len() as u64 <= XML_LIMIT,
            "Animation XML exceeds 32 MiB"
        );
        Self::parse(&xml)
    }

    pub fn pose(pose: FittingPose) -> Self {
        let name = match pose {
            FittingPose::Crouch => "Crouch",
            FittingPose::Sit => "Sit",
            FittingPose::ReachForward => "Forward reach",
            FittingPose::ReachOverhead => "Overhead reach",
            FittingPose::TorsoTwist => "Torso twist",
            FittingPose::CrouchedIdle => "Crouched idle",
            FittingPose::SeatedIdle => "Seated idle",
        };
        let mut clip = AnimationClip::new(Clip {
            name: name.to_string(),
            duration: match pose {
                FittingPose::Crouch => 3.2,
                FittingPose::Sit => 4.0,
                FittingPose::ReachForward => 4.2,
                FittingPose::ReachOverhead => 5.6,
                FittingPose::TorsoTwist => 5.2,
                FittingPose::CrouchedIdle => 5.6,
                FittingPose::SeatedIdle => 7.2,
            },
            layers: vec![],
        });
        clip.2 = Some(pose);
        Self { clips: vec![clip] }
    }

    pub fn clips(&self) -> &[AnimationClip] {
        &self.clips
    }

    fn parse(xml: &str) -> Result<Self> {
        let document = roxmltree::Document::parse_with_options(
            xml,
            roxmltree::ParsingOptions {
                nodes_limit: 1_000_000,
                ..Default::default()
            },
        )?;
        let root = document.root_element();
        ensure!(
            root.has_tag_name("ClipDictionary"),
            "Select a CodeWalker YCD XML export"
        );
        let mut animations = BTreeMap::new();
        for node in items(root, "Animations") {
            let hash = text(node, "Hash")
                .context("Missing animation hash")?
                .to_ascii_lowercase();
            let animation =
                Animation::read(node).with_context(|| format!("Reading animation {hash}"))?;
            ensure!(
                animations.insert(hash, Arc::new(animation)).is_none(),
                "Duplicate animation hash"
            );
        }
        let mut clips = Vec::new();
        for node in items(root, "Clips") {
            let Some(name) = text(node, "Name").or_else(|| text(node, "Hash")) else {
                continue;
            };
            let (duration, mut layers) = match value(node, "Type")? {
                "Animation" => {
                    let layer =
                        layer(node, &animations).with_context(|| format!("Reading clip {name}"))?;
                    ((layer.end - layer.start) / layer.rate, vec![layer])
                }
                "AnimationList" => {
                    let duration = float(value(node, "Duration")?)?;
                    let layers = items(node, "Animations")
                        .map(|entry| layer(entry, &animations))
                        .collect::<Result<Vec<_>>>()
                        .with_context(|| format!("Reading clip {name}"))?;
                    (duration, layers)
                }
                _ => continue,
            };
            layers.retain(|layer| !layer.animation.tracks.is_empty());
            if !layers.is_empty() {
                ensure!(
                    duration.is_finite() && duration >= 0.,
                    "Invalid clip duration"
                );
                clips.push(AnimationClip::new(Clip {
                    name: name.to_owned(),
                    duration,
                    layers,
                }));
            }
        }
        if clips.is_empty() {
            for (name, animation) in animations
                .into_iter()
                .filter(|(_, animation)| !animation.tracks.is_empty())
            {
                clips.push(AnimationClip::from_animation(name, animation));
            }
        }
        ensure!(
            !clips.is_empty(),
            "No supported skeletal or UV animation clips found"
        );
        Ok(Self { clips })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview::Preview;

    fn fixture(tag: u16) -> String {
        format!(
            r#"<ClipDictionary>
            <Clips><Item>
                <Name>test_walk</Name><Type value="Animation"/><AnimationHash>hash_1234</AnimationHash>
                <StartTime value="0"/><EndTime value="2"/><Rate value="2"/>
            </Item></Clips>
            <Animations><Item>
                <Hash>hash_1234</Hash><FrameCount value="3"/><SequenceFrameLimit value="3"/><Duration value="2"/>
                <BoneIds>
                    <Item><BoneId value="{tag}"/><Track value="1"/></Item>
                    <Item><BoneId value="{tag}"/><Track value="5"/></Item>
                    <Item><BoneId value="{tag}"/><Track value="0"/></Item>
                </BoneIds>
                <Sequences><Item><FrameCount value="3"/><SequenceData>
                    <Item><Channels>
                        <Item><Type value="StaticFloat"/><Value value="0"/></Item>
                        <Item><Type value="StaticFloat"/><Value value="0"/></Item>
                        <Item><Type value="IndirectQuantizeFloat"/><Values>0 0.70710678</Values><Frames>0 1 0</Frames></Item>
                        <Item><Type value="CachedQuaternion1"/><QuatIndex value="3"/></Item>
                    </Channels></Item>
                    <Item><Channels><Item><Type value="IgnoredRootMotion"/></Item></Channels></Item>
                    <Item><Channels>
                        <Item><Type value="RawFloat"/><Values>0, 0.1, 0</Values></Item>
                        <Item><Type value="StaticFloat"/><Value value="0"/></Item>
                        <Item><Type value="QuantizeFloat"/><Offset value="0"/><Values>0 0.2 0</Values></Item>
                    </Channels></Item>
                </SequenceData></Item></Sequences>
            </Item></Animations>
        </ClipDictionary>"#
        )
    }

    #[test]
    fn explicit_quaternion_keeps_all_four_channels() -> Result<()> {
        let xml = fixture(42).replace(
            r#"<Item><Type value="CachedQuaternion1"/><QuatIndex value="3"/></Item>"#,
            r#"<Item><Type value="StaticFloat"/><Value value="0.70710678"/></Item>
               <Item><Type value="CachedQuaternion2"/><QuatIndex value="0"/></Item>"#,
        );
        let library = AnimationLibrary::parse(&xml)?;
        let rotation = library.clips()[0].sample(42, 0.5).rotation.unwrap();
        assert!((rotation * Vec3::X).abs_diff_eq(Vec3::Y, 1e-6));
        Ok(())
    }

    #[test]
    fn reads_clip_rate_and_skeletal_channels() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("clip.ycd.xml");
        std::fs::write(&path, fixture(42))?;
        let library = AnimationLibrary::open(&path)?;
        let clip = &library.clips()[0];
        assert_eq!(clip.name(), "test_walk");
        assert_eq!(clip.duration(), 1.);
        assert_eq!(
            clip.sample(42, 0.25).translation,
            Some(Vec3::new(0.05, 0., 0.1))
        );
        let rotated = clip.sample(42, 0.5).rotation.unwrap() * Vec3::X;
        assert!(rotated.abs_diff_eq(Vec3::Y, 1e-6));
        assert!(clip.sample(4, 0.5).rotation.is_none());
        let bad = fixture(42).replace("<Frames>0 1 0</Frames>", "<Frames>0 2 0</Frames>");
        assert!(AnimationLibrary::parse(&bad).is_err());
        Ok(())
    }

    #[test]
    fn uv_clip_transforms_texture_sampling_only_on_compatible_shader() -> Result<()> {
        let mut preview = uv_fixture()?;
        let clip = &preview.animation.clone().unwrap();
        preview.pose_phase = Some(0.);
        let first = preview.render(0., 0., 1., 64, 64);
        preview.pose_phase = Some(0.5);
        let shifted = preview.render(0., 0., 1., 64, 64);
        assert!(
            first != shifted,
            "Animated affine rows did not shift sampled pixels"
        );
        let hit = preview
            .pick_mesh(0., 0., 1., [0.5, 0.5])
            .context("Missing UV test mesh hit")?;
        assert_eq!(hit.uv, Some([0.625, 0.5]));
        preview.surfaces[0].uv_material = None;
        assert!(!preview.animation_uv_matches(clip));
        assert!(first == preview.render(0., 0., 1., 64, 64));
        Ok(())
    }

    fn uv_fixture() -> Result<Preview> {
        let xml = r#"<ClipDictionary><Animations><Item>
          <Hash>scroll</Hash><FrameCount value="2"/><SequenceFrameLimit value="2"/><Duration value="1"/>
          <BoneIds><Item><BoneId value="0"/><Track value="17"/></Item></BoneIds>
          <Sequences><Item><SequenceData><Item><Channels>
            <Item><Type value="StaticFloat"/><Value value="1"/></Item>
            <Item><Type value="StaticFloat"/><Value value="0"/></Item>
            <Item><Type value="RawFloat"/><Values>0 0.75</Values></Item>
          </Channels></Item></SequenceData></Item></Sequences>
        </Item></Animations></ClipDictionary>"#;
        let library = AnimationLibrary::parse(xml)?;
        let clip = &library.clips()[0];
        assert!(clip.has_uv_tracks());
        assert!(!clip.contains(0));
        assert_eq!(clip.uv_rows(0.5), Some([Vec3::new(1., 0., 0.375), Vec3::Y]));
        let mut preview = Preview {
            vertices: vec![
                [-1., 0., -1., 0., 0.],
                [1., 0., -1., 0.5, 0.],
                [0., 0., 1., 0.25, 1.],
            ],
            normals: vec![[0.; 3]; 3],
            has_uv: vec![true; 3],
            triangles: vec![[0, 1, 2]],
            surfaces: vec![crate::preview::materials::Surface {
                uv_material: Some((0, 0)),
                ..Default::default()
            }],
            animation: Some(clip.clone()),
            ..Default::default()
        };
        preview.set_texture(
            image::RgbaImage::from_raw(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255]).unwrap(),
        );
        assert!(preview.animation_uv_matches(clip));
        Ok(preview)
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "Requires D3D11 and GPU worker"]
    fn hardware_uv_playback() -> Result<()> {
        compare_uv_frames(uv_fixture()?, 0.5, false)
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "Requires D3D11, worker and VCLOTH_YCD_UV_SAMPLE"]
    fn hardware_uv_native() -> Result<()> {
        let mut scene = uv_fixture()?;
        let library = AnimationLibrary::open(Path::new(&std::env::var("VCLOTH_YCD_UV_SAMPLE")?))?;
        let (clip, target) = native::moving_uv_target(&library)?;
        // A whole tile of translation looks identical with repeat sampling.
        // Score the actual wrapped motion at each corner of the test triangle.
        let initial = clip.uv_rows_for(target, 0.);
        let phase = (1..=64)
            .map(|i| i as f32 / 64.)
            .max_by(|a, b| {
                let change = |phase| {
                    let rows = clip.uv_rows_for(target, phase);
                    scene
                        .vertices
                        .iter()
                        .map(|v| {
                            let uv = Vec3::new(v[3], v[4], 1.);
                            rows.iter()
                                .zip(initial)
                                .map(|(&row, base)| {
                                    let delta = (row - base).dot(uv);
                                    (delta - delta.round()).powi(2)
                                })
                                .sum::<f32>()
                        })
                        .sum::<f32>()
                };
                change(*a).total_cmp(&change(*b))
            })
            .unwrap();
        scene.animation = Some(clip.clone());
        scene.set_animation_uv_binding(scene.uv_materials()[0], Some(target))?;
        scene.set_texture(image::RgbaImage::from_fn(256, 256, |x, y| {
            image::Rgba([x as u8, y as u8, 128, 255])
        }));
        compare_uv_frames(scene, phase, false)
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "Requires D3D11 and worker"]
    fn hardware_uv_and_bone() -> Result<()> {
        let mut scene = uv_fixture()?;
        let rig = crate::preview::rig::weighted_fixture();
        scene.rigs = rig.rigs;
        scene.skin = vec![None, None, rig.skin[2]];
        let library = AnimationLibrary::parse(
            r#"<ClipDictionary><Animations><Item>
          <Hash>mixed</Hash><FrameCount value="2"/><SequenceFrameLimit value="2"/><Duration value="1"/>
          <BoneIds>
            <Item><BoneId value="0"/><Track value="0"/></Item>
            <Item><BoneId value="0"/><Track value="17"/></Item>
          </BoneIds>
          <Sequences><Item><SequenceData>
            <Item><Channels>
              <Item><Type value="RawFloat"/><Values>0 0.5</Values></Item>
              <Item><Type value="StaticFloat"/><Value value="0"/></Item>
              <Item><Type value="StaticFloat"/><Value value="0"/></Item>
            </Channels></Item>
            <Item><Channels>
              <Item><Type value="StaticFloat"/><Value value="1"/></Item>
              <Item><Type value="StaticFloat"/><Value value="0"/></Item>
              <Item><Type value="RawFloat"/><Values>0 0.75</Values></Item>
            </Channels></Item>
          </SequenceData></Item></Sequences>
        </Item></Animations></ClipDictionary>"#,
        )?;
        scene.animation = Some(library.clips()[0].clone());
        compare_uv_frames(scene, 0.5, true)
    }

    #[cfg(windows)]
    fn compare_uv_frames(mut scene: Preview, shift: f32, moves_mesh: bool) -> Result<()> {
        use crate::preview::{PlaybackCache, TextureQuality, ViewportCamera};
        let cache = PlaybackCache::default();
        let camera = ViewportCamera::new([0., 0., 1.], [0.; 2]);
        // Reference draws replace the worker's resident mesh. Finish them before playback.
        let mut frames = Vec::new();
        for phase in [0., shift] {
            scene.pose_phase = Some(phase);
            let reference = scene
                .accelerated(camera, [256, 256], 256, 1, TextureQuality::Stable)?
                .0;
            frames.push(reference);
        }
        let mut silhouette = 0;
        let mut interior = 0;
        for (a, b) in frames[0]
            .as_chunks::<4>()
            .0
            .iter()
            .zip(frames[1].as_chunks::<4>().0.iter())
        {
            silhouette += usize::from(a[3] != b[3]);
            interior += usize::from(a[3] != 0 && b[3] != 0 && a[..3] != b[..3]);
        }
        eprintln!("{silhouette} silhouette pixels and {interior} interior pixels changed");
        assert_eq!(silhouette > 0, moves_mesh);
        assert!(interior > 100);
        for (phase, index) in [(0., 0), (shift, 1), (0., 0)] {
            scene.pose_phase = Some(phase);
            let (actual, adapter) = cache
                .render(
                    &scene,
                    camera,
                    [256, 256],
                    (256, 1, TextureQuality::Stable),
                    crate::preview::GpuOutput::Rgba,
                    None,
                )
                .context("UV path skipped")??;
            eprintln!("{adapter} UV phase {phase}");
            assert!(actual == frames[index]);
        }
        Ok(())
    }

    #[test]
    fn multi_target_uv_bindings_isolate_rendering_and_picking() -> Result<()> {
        let xml = r#"<ClipDictionary><Animations><Item>
          <Hash>material_uvs</Hash><FrameCount value="1"/><SequenceFrameLimit value="1"/><Duration value="0"/>
          <BoneIds>
            <Item><BoneId value="7"/><Track value="17"/></Item>
            <Item><BoneId value="8"/><Track value="18"/></Item>
          </BoneIds>
          <Sequences><Item><SequenceData>
            <Item><Channels><Item><Type value="StaticVector3"/><Value x="1" y="0" z="0.5"/></Item></Channels></Item>
            <Item><Channels><Item><Type value="StaticVector3"/><Value x="0" y="1" z="0.25"/></Item></Channels></Item>
          </SequenceData></Item></Sequences>
        </Item></Animations></ClipDictionary>"#;
        let library = AnimationLibrary::parse(xml)?;
        let clip = &library.clips()[0];
        assert_eq!(clip.uv_targets(), [7, 8]);
        let mut mesh = Preview {
            vertices: vec![
                [-2., 0., -1., 0.125, 0.25],
                [-0.2, 0., -1., 0.125, 0.25],
                [-1.1, 0., 1., 0.125, 0.25],
                [0.2, 0., -1., 0.125, 0.25],
                [2., 0., -1., 0.125, 0.25],
                [1.1, 0., 1., 0.125, 0.25],
            ],
            has_uv: vec![true; 6],
            normals: vec![[0.; 3]; 6],
            triangles: vec![[0, 1, 2], [3, 4, 5]],
            surfaces: [(0, 0), (0, 1)]
                .into_iter()
                .map(|material| crate::preview::materials::Surface {
                    uv_material: Some(material),
                    ..Default::default()
                })
                .collect(),
            animation: Some(clip.clone()),
            pose_phase: Some(0.),
            ..Default::default()
        };
        // Keep each UV probe inside a solid patch under bilinear sampling.
        mesh.set_texture(image::RgbaImage::from_fn(8, 8, |x, y| {
            image::Rgba(match (x >= 4, y >= 3) {
                (false, false) => [255, 0, 0, 255],
                (true, false) => [0, 0, 255, 255],
                (false, true) => [0, 255, 0, 255],
                (true, true) => [255; 4],
            })
        }));
        let materials = mesh.uv_materials();
        assert_eq!(
            materials.iter().map(|m| m.shader).collect::<Vec<_>>(),
            [0, 1]
        );
        assert!(mesh.animation_uv_compatible(clip));
        assert!(!mesh.animation_uv_matches(clip));
        assert!(
            mesh.set_animation_uv_binding(materials[0], Some(999))
                .is_err()
        );
        let left = [0.25, 0.5];
        let right = [0.75, 0.5];
        let pick = |mesh: &Preview, point| mesh.pick_mesh(0., 0., 1., point).and_then(|hit| hit.uv);
        assert_eq!(pick(&mesh, left), Some([0.125, 0.25]));
        assert_eq!(pick(&mesh, right), Some([0.125, 0.25]));
        mesh.set_animation_uv_binding(materials[0], Some(7))?;
        assert_eq!(mesh.animation_uv_binding(materials[0]), Some(7));
        assert!(mesh.animation_uv_matches(clip));
        assert_eq!(pick(&mesh, left), Some([0.625, 0.25]));
        assert_eq!(pick(&mesh, right), Some([0.125, 0.25]));
        mesh.set_animation_uv_binding(materials[1], Some(8))?;
        assert_eq!(pick(&mesh, right), Some([0.125, 0.5]));
        let pixels = mesh.render(0., 0., 1., 64, 64);
        let left = (32 * 64 + 16) * 4;
        let right = (32 * 64 + 48) * 4;
        assert!(pixels[left + 2] > 64 && pixels[left] == 0);
        assert!(pixels[right + 1] > 64 && pixels[right] == 0);
        mesh.set_animation_uv_binding(materials[0], None)?;
        let pixels = mesh.render(0., 0., 1., 64, 64);
        assert!(pixels[left] > 64 && pixels[left + 2] == 0);
        assert!(pixels[right + 1] > 64 && pixels[right] == 0);
        Ok(())
    }

    #[test]
    fn reads_root_motion_and_direct_facial_tracks() -> Result<()> {
        let xml = r#"<ClipDictionary><Animations><Item>
          <Hash>root_face</Hash><FrameCount value="1"/><SequenceFrameLimit value="1"/><Duration value="0"/>
          <BoneIds>
            <Item><BoneId value="0"/><Track value="5"/></Item>
            <Item><BoneId value="0"/><Track value="6"/></Item>
            <Item><BoneId value="31086"/><Track value="24"/></Item>
            <Item><BoneId value="31086"/><Track value="25"/></Item>
            <Item><BoneId value="42"/><Track value="26"/></Item>
          </BoneIds>
          <Sequences><Item><SequenceData>
            <Item><Channels><Item><Type value="StaticVector3"/><Value x="1" y="2" z="3"/></Item></Channels></Item>
            <Item><Channels><Item><Type value="StaticQuaternion"/><Value x="0" y="0" z="1" w="0"/></Item></Channels></Item>
            <Item><Channels><Item><Type value="StaticFloat"/><Value value="2"/></Item></Channels></Item>
            <Item><Channels><Item><Type value="StaticVector3"/><Value x="1" y="0" z="0"/></Item></Channels></Item>
            <Item><Channels><Item><Type value="StaticQuaternion"/><Value x="0" y="0" z="1" w="0"/></Item></Channels></Item>
          </SequenceData></Item></Sequences>
        </Item></Animations></ClipDictionary>"#;
        let library = AnimationLibrary::parse(xml)?;
        let clip = &library.clips()[0];
        assert!(clip.has_root_motion());
        assert!(clip.has_facial_tracks());
        let root = clip.sample(0, 0.);
        assert_eq!(root.root_translation, Some(Vec3::new(1., 2., 3.)));
        assert_eq!(root.root_rotation, Some(Quat::from_xyzw(0., 0., 1., 0.)));
        let face = clip.sample(31086, 0.);
        assert_eq!(face.face_displacement, Some(0.01));
        assert!((face.face_rotation.unwrap() * Vec3::X).y < 0.);
        assert_eq!(clip.sample(42, 0.).face_rotation, root.root_rotation);
        Ok(())
    }

    #[test]
    #[ignore = "Set VCLOTH_RIG_SAMPLE to an owned Legacy YDD with the freemode rig"]
    fn ycd_xml_animates_owned_weighted_mesh() -> Result<()> {
        let path = std::path::PathBuf::from(std::env::var("VCLOTH_RIG_SAMPLE")?);
        let mut preview = Preview::load(&path, None)?;
        let tags = preview.influencing_tags();
        let tag = tags
            .iter()
            .copied()
            .find(|&tag| tag != 0)
            .context("No weighted non-root joint")?;
        println!(
            "Strongest non-root tag {tag}, head influence {}",
            tags.contains(&31086)
        );
        let xml = fixture(tag);
        let library = AnimationLibrary::parse(&xml)?;
        let clip = &library.clips()[0];
        let head = AnimationLibrary::parse(&fixture(31086))?;
        let choices = [head.clips()[0].clone(), clip.clone()];
        assert_eq!(
            preview.preferred_clip(&choices),
            Some(usize::from(!tags.contains(&31086)))
        );
        assert!(preview.animation_matches(clip) > 0);
        preview.set_texture(image::RgbaImage::from_pixel(1, 1, image::Rgba([255; 4])));
        preview.animation = Some(clip.clone());
        preview.pose_phase = Some(0.);
        // The synthetic 90° spine turn can move an isolated head several head
        // widths from its bind pose. Keep both poses inside the fixed camera.
        let first = preview.render(0., 0., 0.1, 384, 384);
        preview.pose_phase = Some(0.5);
        let middle = preview.render(0., 0., 0.1, 384, 384);
        assert!(
            first != middle,
            "Weighted tag {tag} left the mesh unchanged"
        );
        for frame in [&first, &middle] {
            assert!(frame.as_chunks::<4>().0.iter().any(|pixel| pixel[3] > 0));
        }

        let motion = r#"<ClipDictionary><Animations><Item>
          <Hash>root_shift</Hash><FrameCount value="1"/><SequenceFrameLimit value="1"/><Duration value="0"/>
          <BoneIds><Item><BoneId value="0"/><Track value="5"/></Item></BoneIds>
          <Sequences><Item><SequenceData>
            <Item><Channels><Item><Type value="StaticVector3"/><Value x="0.08" y="0" z="0"/></Item></Channels></Item>
          </SequenceData></Item></Sequences>
        </Item></Animations></ClipDictionary>"#;
        let motion = AnimationLibrary::parse(motion)?;
        preview.animation = Some(motion.clips()[0].clone());
        preview.pose_phase = Some(0.);
        let in_place = preview.render(0., 0., 0.75, 192, 192);
        preview.animation_root_motion = true;
        let translated = preview.render(0., 0., 0.75, 192, 192);
        assert!(
            in_place != translated,
            "Root motion left the mesh unchanged"
        );
        assert!(
            translated
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[3] > 0)
        );
        Ok(())
    }
}

#[test]
fn bundled_runs_move_both_freemode_rigs() -> Result<()> {
    for female in [false, true] {
        let (library, index) = AnimationLibrary::generic_run(female)?;
        let clip = &library.clips()[index];
        assert_eq!(clip.name(), "run_up");
        assert!(clip.duration() > 0.);
        if female {
            // These distal finger tracks carry XYZW and a cache marker in run_up.
            for tag in [4154, 64017] {
                let rotation = clip.sample(tag, 0.).rotation.unwrap();
                assert!(rotation.x.abs() < 0.05 && rotation.w.abs() > 0.8);
            }
        }
        for thigh in [58271, 51826] {
            assert_ne!(
                clip.sample(thigh, 0.).rotation,
                clip.sample(thigh, 0.25).rotation
            );
        }
    }
    Ok(())
}
