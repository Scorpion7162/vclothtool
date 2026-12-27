use super::*;
use crate::preview::{Preview, Skin};
use std::io::Write;

fn pointer(data: &mut [u8], at: usize, target: usize) {
    data[at..at + 8].copy_from_slice(&(0x5000_0000u64 + target as u64).to_le_bytes());
}

#[test]
fn legacy_yed_routes_channels_from_one_source_to_distinct_bones() -> Result<()> {
    let mut data = vec![0u8; 8192];
    pointer(&mut data, 0x30, 0x100);
    data[0x38..0x3c].copy_from_slice(&[1, 0, 1, 0]);
    pointer(&mut data, 0x100, 0x200);
    pointer(&mut data, 0x230, 0x300);
    data[0x238..0x23c].copy_from_slice(&[4, 0, 4, 0]);
    for (index, (tag, track, flags)) in [
        (20u16, 24u8, 0u8),
        (10, 24, 130),
        (21, 25, 0),
        (10, 25, 128),
    ]
    .into_iter()
    .enumerate()
    {
        let at = 0x300 + index * 4;
        data[at..at + 2].copy_from_slice(&tag.to_le_bytes());
        data[at + 2] = track;
        data[at + 3] = flags;
    }
    // An independent synthetic skeleton supplies the two destination tags.
    pointer(&mut data, 0x418, 0x500);
    pointer(&mut data, 0x520, 0x600);
    data[0x55e..0x560].copy_from_slice(&2u16.to_le_bytes());
    for (index, tag) in [20u16, 21].into_iter().enumerate() {
        let at = 0x600 + index * 80;
        data[at + 12..at + 16].copy_from_slice(&1f32.to_le_bytes());
        for axis in [0x20, 0x24, 0x28] {
            data[at + axis..at + axis + 4].copy_from_slice(&1f32.to_le_bytes());
        }
        data[at + 0x32..at + 0x34].copy_from_slice(&u16::MAX.to_le_bytes());
        data[at + 0x44..at + 0x46].copy_from_slice(&tag.to_le_bytes());
    }
    let rig = super::super::Rig::read(&super::super::Buffers(&data, data.len()), 0x400)?
        .context("Missing synthetic skeleton")?;
    let view = Preview {
        rigs: vec![rig],
        ..Default::default()
    };
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("channels.yed");
    let mut file = b"RSC7".to_vec();
    file.extend_from_slice(&25u32.to_le_bytes());
    file.extend_from_slice(&0x0800_0004u32.to_le_bytes());
    file.extend_from_slice(&0u32.to_le_bytes());
    let mut encoder = flate2::write::DeflateEncoder::new(file, Default::default());
    encoder.write_all(&data)?;
    std::fs::write(&path, encoder.finish()?)?;
    let mapping = FacialRetarget::open(&path)?;
    let library = AnimationLibrary::parse(
        r#"<ClipDictionary><Animations><Item>
      <Hash>face</Hash><FrameCount value="1"/><SequenceFrameLimit value="1"/><Duration value="0"/>
      <BoneIds><Item><BoneId value="10"/><Track value="24"/></Item><Item><BoneId value="10"/><Track value="25"/></Item></BoneIds>
      <Sequences><Item><SequenceData>
        <Item><Channels><Item><Type value="StaticFloat"/><Value value="20"/></Item></Channels></Item>
        <Item><Channels><Item><Type value="StaticVector3"/><Value x="1" y="0" z="0"/></Item></Channels></Item>
      </SequenceData></Item></Sequences>
    </Item></Animations></ClipDictionary>"#,
    )?;
    let clip = &library.clips()[0];
    // Swap the two targets in a second equally compatible expression.
    data[0x38..0x3c].copy_from_slice(&[2, 0, 2, 0]);
    pointer(&mut data, 0x108, 0x800);
    pointer(&mut data, 0x830, 0x900);
    data[0x838..0x83c].copy_from_slice(&[4, 0, 4, 0]);
    data.copy_within(0x300..0x310, 0x900);
    data[0x900] = 21;
    data[0x908] = 20;
    let header = std::fs::read(&path)?[..16].to_vec();
    let mut encoder = flate2::write::DeflateEncoder::new(header, Default::default());
    encoder.write_all(&data)?;
    std::fs::write(&path, encoder.finish()?)?;
    let dictionary = FacialRetarget::open(&path)?;
    assert!(view.retarget_facial_clip(clip, &dictionary).is_err());
    let choices = dictionary.choices(clip, &view)?;
    assert_eq!(choices.len(), 2);
    for index in [0, 1, 0] {
        let selected = view.retarget_facial_clip(clip, &choices[index])?;
        assert_eq!(
            selected.sample(20, 0.).face_displacement.is_some(),
            index == 0
        );
        assert_eq!(
            selected.sample(21, 0.).face_displacement.is_some(),
            index == 1
        );
    }
    let mapped = view.retarget_facial_clip(clip, &mapping)?;
    assert_eq!(
        mapped.sample(20, 0.).face_displacement,
        clip.sample(10, 0.).face_displacement
    );
    assert!(mapped.sample(20, 0.).face_displacement.is_some());
    assert!(mapped.sample(20, 0.).face_rotation.is_none());
    assert_eq!(
        mapped.sample(21, 0.).face_rotation,
        clip.sample(10, 0.).face_rotation
    );
    assert!(mapped.sample(21, 0.).face_rotation.is_some());
    assert!(mapped.sample(21, 0.).face_displacement.is_none());
    let rig = &view.rigs[0];
    let matrices = rig.skin_matrices(&rig.globals_with_clip(0., Some(&mapped), 0., false));
    let skin = Skin {
        rig: Some(0),
        bones: [0, 1, 0, 0],
        weights: [128, 127, 0, 0],
    };
    let (point, normal) = skin.transform(&matrices, Vec3::ZERO, Vec3::Y);
    assert!((point.y - 0.1 * 128. / 255.).abs() < 1e-5);
    assert!(normal.distance(Vec3::Y) > 0.01);
    assert!(!mapped.contains(10));
    // Native ambient expressions route multiple Euler controls to one joint.
    data[0x38..0x3c].copy_from_slice(&[1, 0, 1, 0]);
    data[0x238..0x23c].copy_from_slice(&[5, 0, 5, 0]);
    data[0x310..0x314].copy_from_slice(&[11, 0, 25, 128]);
    let header = std::fs::read(&path)?[..16].to_vec();
    let mut encoder = flate2::write::DeflateEncoder::new(header, Default::default());
    encoder.write_all(&data)?;
    std::fs::write(&path, encoder.finish()?)?;
    let pair = AnimationLibrary::parse(
        r#"<ClipDictionary><Animations><Item>
      <Hash>pair</Hash><FrameCount value="1"/><SequenceFrameLimit value="1"/><Duration value="0"/>
      <BoneIds><Item><BoneId value="10"/><Track value="25"/></Item><Item><BoneId value="11"/><Track value="25"/></Item></BoneIds>
      <Sequences><Item><SequenceData>
        <Item><Channels><Item><Type value="StaticVector3"/><Value x="2" y="0" z="0"/></Item></Channels></Item>
        <Item><Channels><Item><Type value="StaticVector3"/><Value x="-1" y="0" z="0"/></Item></Channels></Item>
      </SequenceData></Item></Sequences>
    </Item></Animations></ClipDictionary>"#,
    )?;
    let combined = view.retarget_facial_clip(&pair.clips()[0], &FacialRetarget::open(&path)?)?;
    assert_eq!(
        combined.sample(21, 0.).face_rotation,
        mapped.sample(21, 0.).face_rotation
    );
    assert!(!combined.contains(10) && !combined.contains(11));
    Ok(())
}
