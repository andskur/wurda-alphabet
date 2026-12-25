//! Integration tests for Proto-Germanic phonology profile data and integrity.

use wurda_alphabet::{Alphabet, RulePackPayload, SegmentLength, YesNo};

#[test]
fn builtin_pack_exposes_complete_gem_pro_wiktionary_profile() {
    let alpha = Alphabet::builtin();
    let profiles = alpha.phonology_profiles();
    let profile = profiles
        .iter()
        .find(|p| p.id == "gem-pro.wiktionary")
        .expect("gem-pro.wiktionary profile");
    assert_eq!(profile.id, "gem-pro.wiktionary");
    assert_eq!(profile.language, "gem-pro");
    assert_eq!(profile.notation, "wiktionary");
    assert_eq!(profile.sources, vec!["wiktionary-gem-pro"]);
    assert!(profile.normalise.lowercase);
    assert!(profile.normalise.strip_leading_asterisk);

    // Core spec substitutions and sourced typing/fricative variants are present;
    // every proposed entry cites at least one source.
    for sub in &profile.normalise.substitutions {
        if sub.proposed {
            assert!(
                !sub.sources.is_empty(),
                "proposed substitution '{}' -> '{}' must cite a source",
                sub.from,
                sub.to
            );
        }
    }
    assert!(
        profile
            .normalise
            .substitutions
            .iter()
            .any(|s| s.from == "th" && s.to == "þ" && s.only_if_absent.as_deref() == Some("þ"))
    );
    assert!(
        profile
            .normalise
            .substitutions
            .iter()
            .any(|s| s.from == "ƕ" && s.to == "hw" && s.sources == vec!["kroonen-2013"])
    );
    assert!(
        profile
            .normalise
            .substitutions
            .iter()
            .any(|s| s.from == "ō\u{0302}" && s.to == "ô")
    );
    assert!(
        profile
            .normalise
            .substitutions
            .iter()
            .any(|s| s.from == "ē2" && s.to == "ē₂")
    );
    assert!(
        profile
            .normalise
            .substitutions
            .iter()
            .any(|s| s.from == "-" && s.to == "+" && s.between_elements)
    );
    assert!(
        profile
            .normalise
            .substitutions
            .iter()
            .any(|s| s.from == "đ" && s.to == "d" && s.sources == vec!["kroonen-2013"])
    );
    assert!(!profile.normalise.substitutions.iter().any(|s| matches!(
        s.from.as_str(),
        "ǣ" | "q" | "ã" | "ō\u{0303}" | "ȭ" | "õ" | "ũ"
    )));

    // Key segment mappings match docs/spec.md; proposed entries cite sources.
    for seg in &profile.segment {
        if seg.proposed {
            assert!(
                !seg.sources.is_empty(),
                "proposed segment '{}' must cite a source",
                seg.notation
            );
        }
    }
    let find_seg = |notation: &str| {
        profile
            .segment
            .iter()
            .find(|s| s.notation == notation)
            .unwrap_or_else(|| panic!("missing segment '{notation}'"))
    };
    assert_eq!(find_seg("ē").sound, "ɛ");
    assert_eq!(
        find_seg("ē").features.as_ref().and_then(|f| f.length),
        Some(SegmentLength::Long)
    );
    assert_eq!(find_seg("ê").sound, "ɛ");
    assert!(find_seg("ê").proposed);
    assert_eq!(
        find_seg("ê").features.as_ref().and_then(|f| f.length),
        Some(SegmentLength::Overlong)
    );
    assert_eq!(find_seg("ē₂").sound, "e");
    assert_eq!(
        find_seg("ē₂").features.as_ref().and_then(|f| f.length),
        Some(SegmentLength::Long)
    );
    assert_eq!(find_seg("ǫ̂").sound, "o");
    assert_eq!(
        find_seg("ǫ̂").features.as_ref().and_then(|f| f.length),
        Some(SegmentLength::Overlong)
    );
    assert_eq!(
        find_seg("ǫ̂").features.as_ref().and_then(|f| f.nasal),
        Some(YesNo::Yes)
    );
    assert!(
        profile.segment.iter().all(|s| s.notation != "ǫ"),
        "bare short nasal ǫ must not be in the segment table"
    );
    assert_eq!(find_seg("hw").sound, "xʷ");
    assert_eq!(find_seg("kw").sound, "kʷ");
    assert_eq!(find_seg("gw").sound, "gʷ");
    assert_eq!(find_seg("þ").sound, "θ");
    assert_eq!(find_seg("ŋ").sound, "ŋ");
    assert!(find_seg("ŋ").proposed);
    assert_eq!(find_seg(" ").sound, "#");
    assert_eq!(find_seg("+").sound, "+");

    assert_eq!(profile.rule.len(), 2);
    assert_eq!(profile.rule[0].id, "gem.gemination");
    assert_eq!(profile.rule[1].id, "gem.velar-nasal");
}

#[test]
fn rulepack_rejects_duplicate_segment_boundary_features_and_unsourced_proposed() {
    use sha2::{Digest, Sha256};
    use wurda_alphabet::{RULE_PACK_FORMAT_MAJOR, RULE_PACK_MAGIC, SegmentLength, SegmentMapping};

    fn pack_bytes(payload: &RulePackPayload) -> Vec<u8> {
        let ver = b"2026.12.4";
        let payload_bytes = postcard::to_stdvec(payload).unwrap();
        let hash = Sha256::digest(&payload_bytes);
        let mut out = Vec::new();
        out.extend_from_slice(RULE_PACK_MAGIC);
        out.extend_from_slice(&RULE_PACK_FORMAT_MAJOR.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(ver.len() as u16).to_le_bytes());
        out.extend_from_slice(ver);
        out.extend_from_slice(&hash);
        out.extend_from_slice(&(payload_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&payload_bytes);
        out
    }

    let base = Alphabet::builtin().payload().clone();

    let mut dup_seg = base.clone();
    dup_seg.phonology[0].segment.push(SegmentMapping {
        notation: "a".to_owned(),
        sound: "a".to_owned(),
        features: None,
        proposed: false,
        sources: Vec::new(),
    });
    let err = Alphabet::from_rule_pack(&pack_bytes(&dup_seg)).unwrap_err();
    assert!(err.to_string().contains("notation"), "{err}");

    let mut boundary_feats = base.clone();
    let boundary_idx = boundary_feats.phonology[0]
        .segment
        .iter()
        .position(|s| s.sound == "#")
        .unwrap();
    boundary_feats.phonology[0].segment[boundary_idx].features = Some(wurda_alphabet::FeatureSet {
        length: Some(SegmentLength::Long),
        ..Default::default()
    });
    let err = Alphabet::from_rule_pack(&pack_bytes(&boundary_feats)).unwrap_err();
    assert!(err.to_string().contains("features"), "{err}");

    let mut unsourced_sub = base.clone();
    unsourced_sub.phonology[0].normalise.substitutions[0].proposed = true;
    unsourced_sub.phonology[0].normalise.substitutions[0]
        .sources
        .clear();
    let err = Alphabet::from_rule_pack(&pack_bytes(&unsourced_sub)).unwrap_err();
    assert!(
        err.to_string().contains("substitutions[0].sources"),
        "{err}"
    );

    let mut unknown_sub_src = base.clone();
    unknown_sub_src.phonology[0].normalise.substitutions[0].sources =
        vec!["missing-source".to_owned()];
    let err = Alphabet::from_rule_pack(&pack_bytes(&unknown_sub_src)).unwrap_err();
    assert!(
        err.to_string().contains("substitutions[0].sources[0]"),
        "{err}"
    );

    let mut unsourced_seg = base;
    let gem_pro = unsourced_seg
        .phonology
        .iter()
        .position(|p| p.id == "gem-pro.wiktionary")
        .unwrap();
    let proposed_idx = unsourced_seg.phonology[gem_pro]
        .segment
        .iter()
        .position(|s| s.proposed)
        .unwrap();
    unsourced_seg.phonology[gem_pro].segment[proposed_idx]
        .sources
        .clear();
    let err = Alphabet::from_rule_pack(&pack_bytes(&unsourced_seg)).unwrap_err();
    assert!(
        err.to_string()
            .contains(&format!("segment[{proposed_idx}].sources")),
        "{err}"
    );
}

#[cfg(feature = "authoring")]
mod authoring_tests {
    use wurda_alphabet::authoring::{
        AuthoringInputs, compile_rule_pack_from_inputs, parse_phonology,
    };

    const VALID_SOURCES: &str = include_str!("../data/sources.toml");
    const VALID_BASIS: &str = include_str!("../data/basis.toml");
    const VALID_SOUNDS: &str = include_str!("../data/sounds.toml");
    const VALID_SCRIPT: &str = include_str!("../data/scripts/elder-futhark.toml");
    const VALID_PHONOLOGY: &str = include_str!("../data/phonology/gem-pro.wiktionary.toml");
    const VALID_ORTHOGRAPHY: &str = include_str!("../data/orthography/elder-futhark.early.toml");
    const VALID_TRANSLIT: &str = include_str!("../data/translit/elder-futhark.standard.toml");
    const VALID_PAIRINGS: &str = r#"
format_version = 1
[[pairing]]
id = "gem-pro.elder-futhark"
phonology = "gem-pro.wiktionary"
orthography = "elder-futhark.early"
transliteration = "elder-futhark.standard"
basis = { kind = "convention", text_id = "basis.gem-pro.elder-futhark" }
defaults = { separator = "none", direction = "ltr", max_alternatives = 4 }
"#;

    #[test]
    fn phonology_toml_validates_against_schema_and_compiles() {
        let parsed = parse_phonology("phonology/gem-pro.wiktionary.toml", VALID_PHONOLOGY).unwrap();
        assert_eq!(parsed.id, "gem-pro.wiktionary");
        assert!(parsed.segment.len() >= 38);

        let inputs = AuthoringInputs {
            sources: ("sources.toml", VALID_SOURCES),
            basis: ("basis.toml", VALID_BASIS),
            sounds: ("sounds.toml", VALID_SOUNDS),
            scripts: &[("scripts/elder-futhark.toml", VALID_SCRIPT)],
            phonology: &[("phonology/gem-pro.wiktionary.toml", VALID_PHONOLOGY)],
            orthography: &[("orthography/elder-futhark.early.toml", VALID_ORTHOGRAPHY)],
            transliteration: &[("translit/elder-futhark.standard.toml", VALID_TRANSLIT)],
            pairings: ("pairings.toml", VALID_PAIRINGS),
        };
        let bytes = compile_rule_pack_from_inputs("2026.12.4", &inputs).unwrap();
        assert!(!bytes.is_empty());
    }

    #[test]
    fn broken_phonology_profiles_fail_with_field_names() {
        let bad_dup = format!("{VALID_PHONOLOGY}\n[[segment]]\nnotation = \"a\"\nsound = \"a\"\n");
        let inputs = AuthoringInputs {
            sources: ("sources.toml", VALID_SOURCES),
            basis: ("basis.toml", VALID_BASIS),
            sounds: ("sounds.toml", VALID_SOUNDS),
            scripts: &[("scripts/elder-futhark.toml", VALID_SCRIPT)],
            phonology: &[("phonology/gem-pro.wiktionary.toml", &bad_dup)],
            orthography: &[("orthography/elder-futhark.early.toml", VALID_ORTHOGRAPHY)],
            transliteration: &[("translit/elder-futhark.standard.toml", VALID_TRANSLIT)],
            pairings: ("pairings.toml", VALID_PAIRINGS),
        };
        let err = compile_rule_pack_from_inputs("2026.12.4", &inputs).unwrap_err();
        assert!(
            err.field.contains("segment[") && err.field.contains("notation"),
            "{err}"
        );

        let bad_sound = format!(
            "{VALID_PHONOLOGY}\n[[segment]]\nnotation = \"x\"\nsound = \"missing-sound\"\n"
        );
        let inputs = AuthoringInputs {
            sources: ("sources.toml", VALID_SOURCES),
            basis: ("basis.toml", VALID_BASIS),
            sounds: ("sounds.toml", VALID_SOUNDS),
            scripts: &[("scripts/elder-futhark.toml", VALID_SCRIPT)],
            phonology: &[("phonology/gem-pro.wiktionary.toml", &bad_sound)],
            orthography: &[("orthography/elder-futhark.early.toml", VALID_ORTHOGRAPHY)],
            transliteration: &[("translit/elder-futhark.standard.toml", VALID_TRANSLIT)],
            pairings: ("pairings.toml", VALID_PAIRINGS),
        };
        let err = compile_rule_pack_from_inputs("2026.12.4", &inputs).unwrap_err();
        assert!(
            err.field.contains("segment[") && err.field.contains("sound"),
            "{err}"
        );

        let unsourced_proposed_seg = format!(
            "{VALID_PHONOLOGY}\n[[segment]]\nnotation = \"ø\"\nsound = \"o\"\nproposed = true\n"
        );
        let inputs = AuthoringInputs {
            sources: ("sources.toml", VALID_SOURCES),
            basis: ("basis.toml", VALID_BASIS),
            sounds: ("sounds.toml", VALID_SOUNDS),
            scripts: &[("scripts/elder-futhark.toml", VALID_SCRIPT)],
            phonology: &[("phonology/gem-pro.wiktionary.toml", &unsourced_proposed_seg)],
            orthography: &[("orthography/elder-futhark.early.toml", VALID_ORTHOGRAPHY)],
            transliteration: &[("translit/elder-futhark.standard.toml", VALID_TRANSLIT)],
            pairings: ("pairings.toml", VALID_PAIRINGS),
        };
        let err = compile_rule_pack_from_inputs("2026.12.4", &inputs).unwrap_err();
        assert!(
            err.field.contains("segment[") && err.field.contains("sources"),
            "{err}"
        );
    }
}
