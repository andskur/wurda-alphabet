//! Integration tests for SF-364: Proto-Germanic phonology profile data and integrity.

use wurda_alphabet::{Alphabet, RulePackPayload, SegmentLength, YesNo};

#[test]
fn builtin_pack_exposes_complete_gem_pro_wiktionary_profile() {
    let alpha = Alphabet::builtin();
    let profiles = alpha.phonology_profiles();
    assert_eq!(profiles.len(), 1);

    let profile = &profiles[0];
    assert_eq!(profile.id, "gem-pro.wiktionary");
    assert_eq!(profile.language, "gem-pro");
    assert_eq!(profile.notation, "wiktionary");
    assert_eq!(
        profile.sources,
        vec!["wiktionary-gem-pro", "ringe-2017", "kroonen-2013"]
    );
    assert!(profile.normalise.lowercase);
    assert!(profile.normalise.strip_leading_asterisk);

    // Core spec substitutions and handbook variants are present.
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
            .any(|s| s.from == "ƕ" && s.to == "hw")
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
            .any(|s| s.from == "ǣ" && s.to == "ē")
    );
    assert!(
        profile
            .normalise
            .substitutions
            .iter()
            .any(|s| s.from == "đ" && s.to == "d")
    );
    assert!(
        profile
            .normalise
            .substitutions
            .iter()
            .any(|s| s.from == "q" && s.to == "kw")
    );

    // Key segment mappings match docs/spec.md.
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
    assert_eq!(find_seg("hw").sound, "xʷ");
    assert_eq!(find_seg("kw").sound, "kʷ");
    assert_eq!(find_seg("gw").sound, "gʷ");
    assert_eq!(find_seg("þ").sound, "θ");
    assert_eq!(find_seg("ŋ").sound, "ŋ");
    assert_eq!(find_seg(" ").sound, "#");
    assert_eq!(find_seg("+").sound, "+");

    assert_eq!(profile.rule.len(), 1);
    assert_eq!(profile.rule[0].id, "gem.velar-nasal");
}

#[test]
fn rulepack_rejects_duplicate_segment_notation_and_boundary_features() {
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
    });
    let err = Alphabet::from_rule_pack(&pack_bytes(&dup_seg)).unwrap_err();
    assert!(err.to_string().contains("notation"), "{err}");

    let mut boundary_feats = base;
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
    const VALID_PAIRINGS: &str = include_str!("../data/pairings.toml");

    #[test]
    fn phonology_toml_validates_against_schema_and_compiles() {
        let parsed = parse_phonology("phonology/gem-pro.wiktionary.toml", VALID_PHONOLOGY).unwrap();
        assert_eq!(parsed.id, "gem-pro.wiktionary");
        assert!(parsed.segment.len() >= 40);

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
    }
}
