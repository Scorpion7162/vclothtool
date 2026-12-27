/// GTA clothing sound identifiers in grzyClothTool's slot-specific picker order.
pub fn presets(slot: &str) -> &'static [&'static str] {
    match slot {
        "berd" => &["none", "cloth_scuba"],
        "uppr" => &[
            "none",
            "cloth_default",
            "cloth_upper_bare",
            "cloth_upper_sweater",
            "cloth_upper_shirt_tee",
            "cloth_upper_shirt_cotton_lite",
            "cloth_upper_shirt_cotton_heavy",
            "cloth_upper_jacket_cotton",
            "cloth_upper_jacket_puffy",
            "cloth_upper_jacket_leather",
            "cloth_upper_jacket_suit",
            "cloth_upper_bikini_top",
            "cloth_upper_spacesuit",
            "cloth_upper_alien",
            "cloth_upper_coat_scientist",
            "cloth_upper_cop_vest_helmet",
        ],
        "lowr" => &[
            "none",
            "cloth_default",
            "cloth_lower_cotton",
            "cloth_lower_leather",
            "cloth_lower_shorts",
            "cloth_lower_pants_leather",
            "cloth_lower_pants_denim",
            "cloth_lower_pants_suit",
            "cloth_lower_pants_tight",
            "cloth_lower_skirt_short",
            "cloth_lower_skirt_long",
            "cloth_lower_waterproof",
            "cloth_lower_bare",
            "cloth_lower_ballistic_armour",
            "cloth_lower_extreme",
            "cloth_lower_swat",
            "cloth_lower_fireman",
            "cloth_lower_fireman_lower",
        ],
        "hand" => &["none", "cloth_rappel_parachute", "cloth_heavy_bag"],
        "feet" => &[
            "none",
            "footsteps_generic",
            "shoe_barefoot",
            "shoe_heels",
            "shoe_normal_heels",
            "shoe_high_heels",
            "shoe_heavy_boots",
            "shoe_rubber_boots",
            "shoe_rubber",
            "shoe_flip_flops",
            "shoe_dress_shoes",
            "shoe_trainers",
            "shoe_scuba_flippers",
            "shoe_cowboy_boots",
            "shoe_clown_shoes",
            "shoe_gold_shoes",
            "shoe_silent",
            "shoe_highheel_trainers",
            "shoe_golf_shoes",
        ],
        "accs" => &[
            "none",
            "cloth_default",
            "cloth_upper_shirt_tee",
            "cloth_upper_cotton",
            "cloth_upper_shirt_cotton_lite",
            "cloth_upper_jacket_puffy",
            "cloth_upper_jacket_suit",
            "cloth_upper_ballistic_armour",
            "cloth_upper_bikini_top",
            "cloth_upper_cop_vest",
            "cloth_scuba",
            "cloth_cop_belt",
            "cloth_gas_mask",
            "cloth_tool_belt",
        ],
        "task" => &[
            "none",
            "cloth_ballistic",
            "cloth_backpack",
            "cloth_tool_belt",
        ],
        "jbib" => &[
            "none",
            "cloth_default",
            "cloth_upper_bare",
            "cloth_upper_leather",
            "cloth_upper_sweater",
            "cloth_upper_cotton",
            "cloth_upper_shirt_tee",
            "cloth_upper_shirt_cotton_lite",
            "cloth_upper_shirt_cotton_heavy",
            "cloth_upper_shirt_leather",
            "cloth_upper_jacket_cotton",
            "cloth_upper_jacket_puffy",
            "cloth_upper_jacket_leather",
            "cloth_upper_jacket_suit",
            "cloth_upper_bikini_top",
            "cloth_upper_waterproof",
            "cloth_upper_ballistic_armour",
            "cloth_upper_spacesuit",
            "cloth_upper_swat",
            "cloth_upper_fireman",
            "cloth_upper_kifflom",
            "cloth_upper_alien",
            "cloth_upper_coat_scientist",
            "cloth_upper_cop_vest_helmet",
        ],
        _ => &["none"],
    }
}

/// Durty 3.2.0.5 v5 saves, measured by selecting each slot's named audio choices.
/// IDs are shared across categories. Reject combinations absent from the source picker.
pub(crate) fn durty_preset(slot: &str, id: i64) -> Option<&'static str> {
    Some(match (slot, id) {
        ("uppr" | "jbib", 1) => "cloth_upper_sweater",
        ("uppr" | "jbib", 2) => "cloth_upper_jacket_cotton",
        ("lowr", 3) => "cloth_lower_cotton",
        ("uppr" | "accs" | "jbib", 4) => "cloth_upper_shirt_tee",
        ("feet", 5) => "shoe_trainers",
        ("uppr" | "accs" | "jbib", 6) => "cloth_upper_shirt_cotton_lite",
        ("uppr" | "accs" | "jbib", 7) => "cloth_upper_jacket_puffy",
        ("feet", 8) => "shoe_heavy_boots",
        ("uppr" | "jbib", 9) => "cloth_upper_jacket_leather",
        ("accs" | "jbib", 10) => "cloth_upper_cotton",
        ("uppr" | "accs" | "jbib", 11) => "cloth_upper_jacket_suit",
        ("feet", 12) => "shoe_rubber_boots",
        ("lowr", 13) => "cloth_lower_shorts",
        ("lowr", 14) => "cloth_lower_pants_denim",
        ("feet", 15) => "shoe_rubber",
        ("uppr" | "jbib", 16) => "cloth_upper_shirt_cotton_heavy",
        ("lowr", 17) => "cloth_lower_pants_suit",
        ("feet", 18) => "shoe_flip_flops",
        ("uppr" | "jbib", 19) => "cloth_upper_spacesuit",
        ("feet", 20) => "shoe_dress_shoes",
        ("lowr", 21) => "cloth_lower_skirt_short",
        ("jbib", 22) => "cloth_upper_waterproof",
        ("hand", 23) => "cloth_rappel_parachute",
        ("feet", 24) => "shoe_heels",
        ("lowr", 25) => "cloth_lower_pants_tight",
        ("uppr" | "accs" | "jbib", 26) => "cloth_upper_bikini_top",
        ("jbib", 27) => "cloth_upper_swat",
        ("accs", 28) => "cloth_upper_cop_vest",
        ("jbib", 29) => "cloth_upper_shirt_leather",
        ("lowr", 30) => "cloth_lower_leather",
        ("lowr", 31) => "cloth_lower_pants_leather",
        ("accs" | "jbib", 32) => "cloth_upper_ballistic_armour",
        ("lowr", 33) => "cloth_lower_extreme",
        ("lowr", 34) => "cloth_lower_waterproof",
        ("feet", 35) => "shoe_high_heels",
        ("uppr" | "jbib", 36) => "cloth_upper_bare",
        ("feet", 37) => "shoe_barefoot",
        ("accs" | "berd", 38) => "cloth_scuba",
        ("feet", 39) => "shoe_scuba_flippers",
        ("uppr" | "jbib", 40) => "cloth_upper_alien",
        ("lowr", 41) => "cloth_lower_swat",
        ("lowr", 42) => "cloth_lower_skirt_long",
        ("jbib", 43) => "cloth_upper_leather",
        ("lowr", 44) => "cloth_lower_bare",
        ("feet", 45) => "shoe_highheel_trainers",
        ("lowr", 46) => "cloth_lower_ballistic_armour",
        ("feet", 47) => "shoe_normal_heels",
        ("hand", 48) => "cloth_heavy_bag",
        ("jbib", 49) => "cloth_upper_fireman",
        ("accs", 50) => "cloth_cop_belt",
        ("lowr", 51) => "cloth_lower_fireman",
        ("accs", 52) => "cloth_gas_mask",
        ("jbib", 53) => "cloth_upper_kifflom",
        ("task", 54) => "cloth_ballistic",
        ("feet", 55) => "shoe_cowboy_boots",
        ("task", 56) => "cloth_backpack",
        ("lowr", 57) => "cloth_lower_fireman_lower",
        ("accs", 58) => "cloth_tool_belt",
        ("uppr" | "jbib", 59) => "cloth_upper_coat_scientist",
        ("uppr" | "jbib", 60) => "cloth_upper_cop_vest_helmet",
        ("feet", 61) => "footsteps_generic",
        ("feet", 62) => "shoe_clown_shoes",
        ("feet", 63) => "shoe_golf_shoes",
        ("feet", 64) => "shoe_silent",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::presets;

    #[test]
    fn durty_sounds_have_editor_and_ymt_support() {
        for slot in super::super::SLOTS {
            for id in 0..=255 {
                if let Some(name) = super::durty_preset(slot, id) {
                    assert!(presets(slot).contains(&name), "{slot}: {name}");
                    let sound =
                        super::super::Behavior::from_ymt(super::super::hash(name), None, 0, 0);
                    assert_eq!(sound.sound(), name);
                }
            }
        }
        assert_eq!(super::durty_preset("feet", 42), None);
        assert_eq!(
            super::durty_preset("lowr", 42),
            Some("cloth_lower_skirt_long")
        );
        assert_eq!(super::durty_preset("p_head", 38), None);
    }

    #[test]
    fn sound_choices_follow_garment_type() {
        assert_eq!(presets("berd"), &["none", "cloth_scuba"]);
        assert!(presets("feet").contains(&"shoe_high_heels"));
        assert!(!presets("lowr").contains(&"shoe_high_heels"));
        assert!(presets("jbib").contains(&"cloth_upper_waterproof"));
        assert_eq!(presets("p_head"), &["none"]);
        assert_eq!(presets("unknown"), &["none"]);
    }

    #[test]
    fn default_is_first_and_choices_are_unique() {
        for slot in [
            "berd", "uppr", "lowr", "hand", "feet", "accs", "task", "jbib",
        ] {
            let choices = presets(slot);
            assert_eq!(choices[0], "none");
            assert!(choices.len() > 1);
            for (i, choice) in choices.iter().enumerate() {
                assert!(!choices[..i].contains(choice));
            }
        }
    }
}
