// grzyClothTool uses the same DrawableFlags mask for components and props.
// The zero value means no flags selected.
pub fn options() -> &'static [(&'static str, u32)] {
    &[
        ("Bulky", 1),
        ("Job", 2),
        ("Sunny", 4),
        ("Wet", 8),
        ("Cold", 16),
        ("Remove in vehicles", 32),
        ("Bike only", 64),
        ("Outdoors only", 128),
        ("Fire retardant", 256),
        ("Armoured", 512),
        ("Lightly armoured", 1024),
        ("High detail", 2048),
        ("Motorcycle helmet", 4096),
        ("Random helmet", 8192),
        ("Script helmet", 16384),
        ("Flight equipment", 32768),
        ("Hide in first person", 65536),
        ("Hat physics 2", 131072),
        ("Pilot equipment", 262144),
        ("More wetness", 524288),
        ("Less wetness", 1048576),
    ]
}

/// Stock freemode defaults from https://docs.gta.clothing/game-mechanics/behaviour-flags.
/// Only replace user-facing behavior bits. Preserve unrelated and unknown bits.
pub fn usual(slot: &str, current: u32) -> u32 {
    const BULKY: u32 = 1;
    const VEHICLE: u32 = 32;
    const HIDE_FP: u32 = 65536;
    const COMMON: u32 = BULKY | VEHICLE | 64 | 512 | 1024 | HIDE_FP;
    let (editable, defaults) = match slot {
        "p_head" => (
            COMMON | 4096 | 8192 | 32768 | 131072 | 262144,
            BULKY | VEHICLE | HIDE_FP,
        ),
        "hand" => (COMMON, VEHICLE),
        "head" => (COMMON, HIDE_FP),
        _ => return current,
    };
    (current & !editable) | defaults
}

pub fn names(bits: u32) -> String {
    options()
        .iter()
        .filter_map(|&(name, bit)| (bits & bit != 0).then_some(name))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::options;

    #[test]
    fn usual_settings_are_idempotent_and_preserve_other_bits() {
        for (slot, expected) in [("p_head", 65569), ("head", 65536), ("hand", 32)] {
            let other = 0x80000000 | 2048;
            let result = super::usual(slot, other | 512 | 64);
            assert_eq!(result, other | expected);
            assert_eq!(super::usual(slot, result), result);
        }
        assert_eq!(super::usual("jbib", 513), 513);
        assert_eq!(super::usual("p_head", 4096), 65569);
    }
    #[test]
    fn components_and_props_expose_all_drawable_bits() {
        assert_eq!(options().len(), 21);
        for (index, &(label, mask)) in options().iter().enumerate() {
            assert!(!label.is_empty());
            assert_eq!(mask, 1 << index);
        }
        assert_eq!(options()[16], ("Hide in first person", 65536));
    }
}
