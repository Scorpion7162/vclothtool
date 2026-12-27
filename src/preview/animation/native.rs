// Legacy clip dictionary and channel layouts follow CodeWalker Clip.cs.
use super::*;
use crate::preview::{Buffers, Resource};
use std::collections::BTreeSet;

const MAX_MAP_ENTRIES: usize = 4096;
const MAX_TRACKS: usize = 4096;
const MAX_CHANNEL_SAMPLES: usize = 16_000_000;

pub(super) fn parse((file, header): (Resource, [u8; 16])) -> Result<AnimationLibrary> {
    ensure!(
        header[4..8] == 46u32.to_le_bytes(),
        "Expected a Legacy version 46 YCD"
    );
    let b = file.buffers();
    let mut animations = BTreeMap::new();
    let mut budget = MAX_CHANNEL_SAMPLES;
    let mut clips = Vec::new();
    for entry in entries(&b, 0x28, b.short(0x30)?)? {
        let at = b.ptr(entry + 8)?;
        let length = b.short(at + 0x20)?;
        ensure!(length <= 4096, "Oversized YCD clip name");
        let name = if length == 0 {
            format!("hash_{:08X}", b.word(entry)?)
        } else {
            let start = b.ptr(at + 0x18)?;
            let full =
                b.0.get(start..start + length)
                    .context("Truncated YCD clip name")?;
            let full = std::str::from_utf8(full)?;
            let short = full.rsplit(['/', '\\']).next().unwrap();
            short.strip_suffix(".clip").unwrap_or(short).to_owned()
        };
        let mut read_layer = |time: usize, pointer: usize| -> Result<Layer> {
            let address = b.ptr(pointer)?;
            let animation = match animations.entry(address) {
                std::collections::btree_map::Entry::Occupied(entry) => Arc::clone(entry.get()),
                std::collections::btree_map::Entry::Vacant(entry) => {
                    Arc::clone(entry.insert(Arc::new(animation(&b, address, &mut budget)?)))
                }
            };
            let start = b.float(time)?;
            let end = b.float(time + 4)?;
            let rate = b.float(time + 8)?;
            ensure!(
                start >= 0. && end >= start && rate > 0.,
                "Invalid YCD playback range"
            );
            Ok(Layer {
                animation,
                start,
                end,
                rate,
            })
        };
        let (duration, mut layers) = match b.word(at + 0x10)? {
            1 => {
                let layer = read_layer(at + 0x58, at + 0x50)
                    .with_context(|| format!("Reading clip {name}"))?;
                ((layer.end - layer.start) / layer.rate, vec![layer])
            }
            2 => {
                let count = b.short(at + 0x58)?;
                ensure!(count <= MAX_TRACKS, "Too many YCD clip layers");
                if count == 0 {
                    continue;
                }
                let start = b.ptr(at + 0x50)?;
                let layers = (0..count)
                    .map(|i| {
                        let offset = start + 24 * i;
                        read_layer(offset, offset + 16)
                    })
                    .collect::<Result<Vec<_>>>()
                    .with_context(|| format!("Reading clip {name}"))?;
                (b.float(at + 0x60)?, layers)
            }
            _ => continue,
        };
        layers.retain(|layer| !layer.animation.tracks.is_empty());
        if !layers.is_empty() {
            ensure!(
                duration.is_finite() && duration >= 0.,
                "Invalid YCD clip duration"
            );
            clips.push(AnimationClip::new(Clip {
                name,
                duration,
                layers,
            }));
        }
    }
    // Some authored dictionaries provide animations without clip descriptors.
    if clips.is_empty() && animations.is_empty() && b.read::<8>(0x18)? != [0; 8] {
        let map = b.ptr(0x18)?;
        for entry in entries(&b, map + 0x18, b.short(map + 0x20)?)? {
            let animation = Arc::new(animation(&b, b.ptr(entry + 8)?, &mut budget)?);
            if animation.tracks.is_empty() {
                continue;
            }
            let name = format!("hash_{:08X}", b.word(entry)?);
            clips.push(AnimationClip::from_animation(name, animation));
        }
    }
    ensure!(
        !clips.is_empty(),
        "No supported skeletal or UV animation clips found"
    );
    clips.sort_by(|a, b| a.name().cmp(b.name()));
    Ok(AnimationLibrary { clips })
}

fn entries(b: &Buffers<'_>, pointer: usize, count: usize) -> Result<Vec<usize>> {
    ensure!(count <= MAX_MAP_ENTRIES, "Oversized YCD map");
    let mut seen = BTreeSet::new();
    let mut entries = Vec::new();
    if count == 0 {
        return Ok(entries);
    }
    let start = b.ptr(pointer)?;
    for i in 0..count {
        let mut slot = start + i * 8;
        while b.read::<8>(slot)? != [0; 8] {
            let at = b.ptr(slot)?;
            if !seen.insert(at) {
                break;
            }
            ensure!(entries.len() < MAX_MAP_ENTRIES, "Oversized YCD map");
            entries.push(at);
            slot = at + 16;
        }
    }
    Ok(entries)
}

fn animation(b: &Buffers<'_>, at: usize, budget: &mut usize) -> Result<Animation> {
    let frame_count = b.short(at + 0x14)?;
    let sequence_limit = b.short(at + 0x16)?;
    let duration = b.float(at + 0x18)?;
    ensure!(
        frame_count > 0 && sequence_limit > 0 && duration >= 0.,
        "Invalid YCD animation timing"
    );
    let count = b.short(at + 0x58)?;
    ensure!(count <= MAX_TRACKS, "Too many YCD bone tracks");
    let mut facial_formats = BTreeMap::new();
    let mut order = Vec::with_capacity(count);
    let mut tracks = BTreeMap::<u16, [Option<usize>; TrackKind::COUNT]>::new();
    if count > 0 {
        let bones = b.ptr(at + 0x50)?;
        for i in 0..count {
            let [left, right, format, kind] = b.read::<4>(bones + i * 4)?;
            let tag = u16::from_le_bytes([left, right]);
            let kind = TrackKind::read(tag, usize::from(kind));
            if let Some(kind) = kind {
                if matches!(
                    kind,
                    TrackKind::FaceDisplacement | TrackKind::FaceEuler | TrackKind::FaceRotation
                ) {
                    facial_formats.insert(
                        (tag, kind as usize - TrackKind::FaceDisplacement as usize),
                        format,
                    );
                }
                tracks.entry(tag).or_default()[kind as usize] = Some(i);
            }
            order.push(kind);
        }
    }
    let mut sequences = Vec::new();
    if !tracks.is_empty() {
        for ptr in b.list(at + 0x40)? {
            sequences.push(sequence(b, ptr, &order, budget)?);
        }
        ensure!(
            sequences.len() >= (frame_count - 1).div_ceil(sequence_limit).max(1),
            "YCD has missing frame sequences"
        );
    }
    Ok(Animation {
        frame_count,
        sequence_limit,
        duration,
        facial_formats,
        tracks,
        sequences,
    })
}

struct Reader<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, size: usize) -> Result<&'a [u8]> {
        let bytes = self
            .bytes
            .get(self.position..self.position + size)
            .context("Truncated YCD channel")?;
        self.position += size;
        Ok(bytes)
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }

    fn float(&mut self) -> Result<f32> {
        finite(f32::from_bits(self.u32()?))
    }
}

fn finite(value: f32) -> Result<f32> {
    ensure!(
        value.is_finite() && value.abs() <= 1e8,
        "Invalid YCD channel value"
    );
    Ok(value)
}

struct Bits<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl Bits<'_> {
    fn take(&mut self, count: usize) -> Result<u32> {
        ensure!(
            count <= 32 && self.position + count <= self.bytes.len() * 8,
            "Truncated YCD channel bits"
        );
        let shift = self.position % 8;
        let start = self.position / 8;
        let end = (self.position + count).div_ceil(8);
        let mut word = [0; 8];
        word[..end - start].copy_from_slice(&self.bytes[start..end]);
        self.position += count;
        Ok(((u64::from_le_bytes(word) >> shift) & ((1u64 << count) - 1)) as u32)
    }
}

fn linear(
    data: &[u8],
    frames: usize,
    chunk: usize,
    counts: u32,
    quantum: f32,
    offset: f32,
) -> Result<Vec<f32>> {
    ensure!(chunk > 0, "Invalid YCD linear chunk size");
    let [offset_bits, base_bits, delta_bits, _] = counts.to_le_bytes().map(usize::from);
    ensure!(
        offset_bits <= 32 && base_bits <= 32 && delta_bits <= 31,
        "Invalid YCD linear channel bit widths"
    );
    let mut reader = Bits {
        bytes: data,
        position: 0,
    };
    let chunks = frames.div_ceil(chunk);
    let offsets = (0..chunks)
        .map(|_| reader.take(offset_bits).map(|v| v as usize))
        .collect::<Result<Vec<_>>>()?;
    let starts = (0..chunks)
        .map(|_| reader.take(base_bits).map(i64::from))
        .collect::<Result<Vec<_>>>()?;
    let delta_start = reader.position;
    let mut samples = Vec::with_capacity(frames);
    for (chunk_offset, mut sample) in offsets.into_iter().zip(starts) {
        reader.position = delta_start + chunk_offset;
        let mut velocity = 0i64;
        let count = chunk.min(frames - samples.len());
        for frame in 0..count {
            samples.push(finite(sample as f32 * quantum + offset)?);
            if frame + 1 == count {
                break;
            }
            let low = i64::from(reader.take(delta_bits)?);
            let mut high = 0i64;
            while reader.take(1)? == 0 {
                high += 1;
                ensure!(high <= 1_000_000, "Invalid YCD linear channel delta");
            }
            let magnitude = (high << delta_bits) | low;
            let delta = if magnitude != 0 && reader.take(1)? == 1 {
                -magnitude
            } else {
                magnitude
            };
            velocity = velocity
                .checked_add(delta)
                .context("YCD velocity overflow")?;
            sample = sample
                .checked_add(velocity)
                .context("YCD sample overflow")?;
        }
    }
    Ok(samples)
}

fn sequence(
    b: &Buffers<'_>,
    at: usize,
    order: &[Option<TrackKind>],
    budget: &mut usize,
) -> Result<Vec<Option<Track>>> {
    let start = at + 32;
    let data =
        b.0.get(start..start + b.word(at + 4)?)
            .context("Truncated YCD sequence")?;
    let frame_offset = b.word(at + 12)?;
    let frames = b.short(at + 22)?;
    ensure!(frames > 0, "Empty YCD sequence");
    let frame_stride = b.short(at + 24)?;
    let chunk = usize::from(b.read::<1>(at + 30)?[0]);
    let counts = frame_offset + frames * frame_stride;
    let metadata = data
        .get(..frame_offset)
        .context("Invalid YCD sequence frame offset")?;
    let mut metadata = Reader {
        bytes: metadata,
        position: 0,
    };
    let frame_bytes = data
        .get(frame_offset..counts)
        .context("Invalid YCD frame data")?;
    let mut counts = Reader {
        bytes: data.get(counts..).context("Invalid YCD channel table")?,
        position: 0,
    };
    let mut indices = Reader {
        bytes: counts.bytes,
        position: 18,
    };
    let mut packed_offset = 0;
    let mut channels: Vec<[Option<Channel>; 4]> =
        (0..order.len()).map(|_| Default::default()).collect();
    let mut missing = vec![None; order.len()];
    for kind in 0..9 {
        let count = u16::from_le_bytes(counts.take(2)?.try_into()?) as usize;
        for _ in 0..count {
            let id = u16::from_le_bytes(indices.take(2)?.try_into()?) as usize;
            let track = id >> 2;
            let position = id & 3;
            let needed = order.get(track).is_some_and(Option::is_some);
            let values = &mut metadata;
            let mut packed = |width: usize,
                              decode: &mut dyn FnMut(u32) -> Result<f32>|
             -> Result<Option<Channel>> {
                ensure!(
                    width <= 32 && packed_offset + width <= frame_stride * 8,
                    "Invalid YCD frame stride"
                );
                let offset = packed_offset;
                packed_offset += width;
                if !needed {
                    return Ok(None);
                }
                if width == 0 {
                    return Ok(Some(Channel::Constant(decode(0)?)));
                }
                *budget = budget
                    .checked_sub(frames)
                    .context("YCD has too many channel samples")?;
                let values = frame_bytes
                    .chunks_exact(frame_stride.max(1))
                    .map(|frame| {
                        decode(
                            Bits {
                                bytes: frame,
                                position: offset,
                            }
                            .take(width)?,
                        )
                    })
                    .collect::<Result<Vec<_>>>()?;
                Ok(Some(Channel::Samples(values)))
            };
            match kind {
                0..=2 => {
                    let dimensions = [3, 3, 1][kind];
                    let mut length = 0.;
                    for i in 0..dimensions {
                        let value = values.float()?;
                        length += value * value;
                        if needed {
                            let slot = channels[track]
                                .get_mut(position + i)
                                .context("Invalid YCD static channel index")?;
                            *slot = Some(Channel::Constant(value));
                        }
                    }
                    if needed && kind == 0 {
                        ensure!(position == 0, "Invalid static YCD quaternion index");
                        channels[track][3] =
                            Some(Channel::Constant((1_f32 - length).max(0.).sqrt()));
                    }
                }
                3 => {
                    let samples = packed(32, &mut |raw| finite(f32::from_bits(raw)))?;
                    if needed {
                        channels[track][position] = samples;
                    }
                }
                4 => {
                    let bits = values.u32()? as usize;
                    let quantum = values.float()?;
                    let offset = values.float()?;
                    let samples = packed(bits, &mut |raw| finite(raw as f32 * quantum + offset))?;
                    if needed {
                        channels[track][position] = samples;
                    }
                }
                5 => {
                    let frame_bits = values.u32()? as usize;
                    let value_bits = values.u32()? as usize;
                    let words = values.u32()? as usize;
                    let quantum = values.float()?;
                    let offset = values.float()?;
                    let table = values.take(words * 4)?;
                    ensure!(
                        (1..=32).contains(&value_bits) && frame_bits <= 32,
                        "Invalid YCD indexed channel widths"
                    );
                    let size =
                        (table.len() * 8 / value_bits).min(((1u64 << frame_bits) - 1) as usize);
                    let samples = packed(frame_bits, &mut |index| {
                        let index = index as usize;
                        ensure!(index < size, "YCD indexed channel sample outside table");
                        let encoded = Bits {
                            bytes: table,
                            position: index * value_bits,
                        }
                        .take(value_bits)?;
                        finite(encoded as f32 * quantum + offset)
                    })?;
                    if needed {
                        channels[track][position] = samples;
                    }
                }
                6 => {
                    let words = values.u32()? as usize;
                    let payload = values.take(
                        words
                            .checked_mul(4)
                            .and_then(|n| n.checked_sub(4))
                            .context("Invalid YCD linear channel size")?,
                    )?;
                    if needed {
                        let mut reader = Reader {
                            bytes: payload,
                            position: 0,
                        };
                        let counts = reader.u32()?;
                        let quantum = reader.float()?;
                        let offset = reader.float()?;
                        *budget = budget
                            .checked_sub(frames)
                            .context("YCD has too many channel samples")?;
                        channels[track][position] = Some(Channel::Samples(linear(
                            &payload[12..],
                            frames,
                            chunk,
                            counts,
                            quantum,
                            offset,
                        )?));
                    }
                }
                // A cached quaternion can already carry all four XYZW channels.
                7 | 8 if needed && channels[track][3].is_none() => missing[track] = Some(position),
                _ => {}
            }
        }
        indices.take((count.next_multiple_of(4) - count) * 2)?;
    }
    channels
        .into_iter()
        .zip(missing)
        .zip(order)
        .map(|((channels, missing), &kind)| {
            let Some(kind) = kind else {
                return Ok(None);
            };
            let width = if missing.is_some() { 3 } else { kind.width() };
            let values = channels
                .into_iter()
                .take(width)
                .collect::<Option<Vec<_>>>()
                .context("Incomplete YCD skeletal channel")?;
            Ok(Some(Track {
                values,
                missing_quaternion_component: missing,
            }))
        })
        .collect()
}

#[cfg(test)]
fn moving_pose(library: &AnimationLibrary) -> Result<(&AnimationClip, f32)> {
    // Interpolating identical samples can still change the final bit.
    let moved =
        |a: Option<Vec3>, b: Option<Vec3>| a.zip(b).is_some_and(|(a, b)| !a.abs_diff_eq(b, 1e-6));
    let rotated = |a: Option<Quat>, b: Option<Quat>| {
        a.zip(b)
            .is_some_and(|(a, b)| !a.abs_diff_eq(b, 1e-6) && !a.abs_diff_eq(-b, 1e-6))
    };
    for clip in library.clips() {
        for layer in &clip.0.layers {
            for &tag in layer.animation.tracks.keys() {
                let first = clip.sample(tag, 0.);
                for phase in [0.5, 0.25, 0.75, 1.] {
                    let next = clip.sample(tag, phase);
                    if rotated(first.rotation, next.rotation)
                        || moved(first.translation, next.translation)
                        || moved(first.scale, next.scale)
                        || moved(first.root_translation, next.root_translation)
                        || rotated(first.root_rotation, next.root_rotation)
                        || rotated(first.face_rotation, next.face_rotation)
                        || first
                            .face_displacement
                            .zip(next.face_displacement)
                            .is_some_and(|(a, b)| (a - b).abs() > 1e-6)
                    {
                        return Ok((clip, phase));
                    }
                }
            }
        }
    }
    anyhow::bail!("No changing native skeletal or facial track")
}

#[test]
#[ignore = "Set VCLOTH_YCD_SAMPLE to an owned Legacy skeletal YCD"]
fn legacy_binary_clip_sample() -> Result<()> {
    let path = Path::new(&std::env::var("VCLOTH_YCD_SAMPLE")?).to_owned();
    let library = AnimationLibrary::open(&path)?;
    for clip in library.clips() {
        println!(
            "{} {:.3}s, root motion: {}, facial: {}",
            clip.name(),
            clip.duration(),
            clip.has_root_motion(),
            clip.has_facial_tracks()
        );
    }
    let (clip, phase) = moving_pose(&library)?;
    if let Some(mesh) = std::env::var_os("VCLOTH_YCD_RIG_SAMPLE") {
        let mut preview = crate::preview::Preview::load(Path::new(&mesh), None)?;
        assert!(preview.animation_matches(clip) > 0);
        preview.set_texture(image::RgbaImage::from_pixel(1, 1, image::Rgba([255; 4])));
        preview.animation = Some(clip.clone());
        preview.pose_phase = Some(0.);
        let first = preview.render(0., 0., 0.4, 192, 192);
        preview.pose_phase = Some(phase);
        let next = preview.render(0., 0., 0.4, 192, 192);
        assert!(
            first != next,
            "Native clip did not change the rendered weighted mesh"
        );
    }
    Ok(())
}

#[test]
fn native_channel_bits_and_linear_deltas() -> Result<()> {
    let mut bits = Bits {
        bytes: &[0b1011_0100, 0b0010_0101],
        position: 6,
    };
    assert_eq!(bits.take(5)?, 0b10110);
    assert_eq!(bits.take(0)?, 0);
    assert!(bits.take(6).is_err());
    // Base 1, then changes of +1 and -1 to the running velocity.
    assert_eq!(
        linear(&[0b1101_1001, 0b0000_0001], 3, 4, 0x010300, 1., 0.)?,
        [1., 2., 2.]
    );
    Ok(())
}

#[cfg(test)]
pub(super) fn moving_uv_target(library: &AnimationLibrary) -> Result<(&AnimationClip, u16)> {
    for clip in library.clips() {
        for target in clip.uv_targets() {
            let first = clip.uv_rows_for(target, 0.);
            if (1..=10).any(|step| {
                clip.uv_rows_for(target, step as f32 / 10.)
                    .into_iter()
                    .zip(first)
                    .any(|(a, b)| !a.abs_diff_eq(b, 1e-6))
            }) {
                return Ok((clip, target));
            }
        }
    }
    anyhow::bail!("No changing UV target")
}

#[test]
fn static_face_is_not_motion_and_second_uv_target_can_move() -> Result<()> {
    let xml = r#"<ClipDictionary><Animations><Item>
      <Hash>mixed</Hash><FrameCount value="2"/><SequenceFrameLimit value="2"/><Duration value="1"/>
      <BoneIds>
        <Item><BoneId value="20"/><Track value="24"/></Item>
        <Item><BoneId value="7"/><Track value="17"/></Item>
        <Item><BoneId value="8"/><Track value="18"/></Item>
      </BoneIds>
      <Sequences><Item><SequenceData>
        <Item><Channels><Item><Type value="RawFloat"/><Values>5 5</Values></Item></Channels></Item>
        <Item><Channels><Item><Type value="StaticVector3"/><Value x="1" y="0" z="0"/></Item></Channels></Item>
        <Item><Channels>
          <Item><Type value="StaticFloat"/><Value value="0"/></Item>
          <Item><Type value="StaticFloat"/><Value value="1"/></Item>
          <Item><Type value="RawFloat"/><Values>0 0.5</Values></Item>
        </Channels></Item>
      </SequenceData></Item></Sequences>
    </Item></Animations></ClipDictionary>"#;
    let library = AnimationLibrary::parse(xml)?;
    assert!(library.clips()[0].has_facial_tracks());
    assert!(moving_pose(&library).is_err());
    assert_eq!(moving_uv_target(&library)?.1, 8);
    let moving = AnimationLibrary::parse(&xml.replace("5 5", "5 6"))?;
    assert!(moving_pose(&moving).is_ok());
    Ok(())
}

#[test]
#[ignore = "Set VCLOTH_YCD_UV_SAMPLE to an owned Legacy YCD with UV tracks"]
fn legacy_binary_uv_clip_sample() -> Result<()> {
    let path = Path::new(&std::env::var("VCLOTH_YCD_UV_SAMPLE")?).to_owned();
    let library = AnimationLibrary::open(&path)?;
    let (clip, target) = moving_uv_target(&library)?;
    println!(
        "{}: {:.3} seconds, target {target}, initial UV rows {:?}",
        clip.name(),
        clip.duration(),
        clip.uv_rows_for(target, 0.)
    );
    Ok(())
}
