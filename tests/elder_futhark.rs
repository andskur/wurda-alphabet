//! Integration tests for SF-362: complete Elder Futhark 24-rune script and sound inventory.

use std::collections::BTreeSet;

use wurda_alphabet::{Alphabet, BUILTIN_RULE_PACK};

#[test]
fn elder_futhark_has_all_24_runes_three_aettir_and_sources() {
    let from_bytes = Alphabet::from_rule_pack(BUILTIN_RULE_PACK).unwrap();
    let builtin = Alphabet::builtin();
    assert_eq!(&from_bytes, builtin);

    let sound_ids: BTreeSet<&str> = builtin.sounds().iter().map(|s| s.id.as_str()).collect();
    assert_eq!(sound_ids.len(), 27, "expected all 27 v0.1 sounds");

    let source_ids: BTreeSet<&str> = builtin.sources().iter().map(|s| s.id.as_str()).collect();
    for required_src in [
        "jhsl-2015-0004",
        "rundata",
        "barnes-2012",
        "antonsen-1975",
        "kj",
        "wikipedia-elder-futhark",
        "wikipedia-haglaz",
        "wikipedia-eihwaz",
        "unicode-runic",
        "ipa-handbook-1999",
    ] {
        assert!(
            source_ids.contains(required_src),
            "missing source '{required_src}'"
        );
    }

    let script = builtin
        .scripts()
        .iter()
        .find(|s| s.id == "elder-futhark")
        .expect("elder-futhark script present");
    assert_eq!(script.letters.len(), 24);

    let expected_order = [
        ("elder.fehu", "ᚠ", "f", 1u8),
        ("elder.uruz", "ᚢ", "u", 1),
        ("elder.thurisaz", "ᚦ", "þ", 1),
        ("elder.ansuz", "ᚨ", "a", 1),
        ("elder.raido", "ᚱ", "r", 1),
        ("elder.kaunan", "ᚲ", "k", 1),
        ("elder.gebo", "ᚷ", "g", 1),
        ("elder.wunjo", "ᚹ", "w", 1),
        ("elder.hagalaz", "ᚺ", "h", 2),
        ("elder.naudiz", "ᚾ", "n", 2),
        ("elder.isaz", "ᛁ", "i", 2),
        ("elder.jera", "ᛃ", "j", 2),
        ("elder.eihwaz", "ᛇ", "ï", 2),
        ("elder.pertho", "ᛈ", "p", 2),
        ("elder.algiz", "ᛉ", "z", 2),
        ("elder.sowilo", "ᛊ", "s", 2),
        ("elder.tiwaz", "ᛏ", "t", 3),
        ("elder.berkanan", "ᛒ", "b", 3),
        ("elder.ehwaz", "ᛖ", "e", 3),
        ("elder.mannaz", "ᛗ", "m", 3),
        ("elder.laguz", "ᛚ", "l", 3),
        ("elder.ingwaz", "ᛜ", "ŋ", 3),
        ("elder.othala", "ᛟ", "o", 3),
        ("elder.dagaz", "ᛞ", "d", 3),
    ];

    for (idx, (id, ch, translit, aett)) in expected_order.iter().enumerate() {
        let letter = &script.letters[idx];
        assert_eq!(letter.id, *id);
        assert_eq!(letter.char.as_deref(), Some(*ch));
        assert_eq!(letter.translit, *translit);
        assert_eq!(letter.aett, Some(*aett));
        assert!(!letter.names.is_empty(), "letter {id} must have names");
        for name in &letter.names {
            assert!(!name.language.is_empty());
            assert!(
                source_ids.contains(name.source.as_str()),
                "unknown source '{}' on {id}",
                name.source
            );
        }
        for snd in &letter.sounds {
            assert!(
                sound_ids.contains(snd.as_str()),
                "unknown sound '{snd}' on {id}"
            );
        }
        for var in &letter.variants {
            assert!(
                source_ids.contains(var.source.as_str()),
                "unknown variant source '{}' on {id}",
                var.source
            );
        }
    }

    for aett_num in 1..=3u8 {
        let count = script
            .letters
            .iter()
            .filter(|l| l.aett == Some(aett_num))
            .count();
        assert_eq!(count, 8, "aett {aett_num} must have 8 letters");
    }

    // Check disputed eihwaz, early attestation markers, accepted translits, and variants.
    let eihwaz = &script.letters[12];
    assert!(eihwaz.disputed);
    assert!(eihwaz.sounds.is_empty());
    assert_eq!(eihwaz.first_attested, Some(400));
    assert_eq!(eihwaz.names.len(), 2);

    assert_eq!(script.letters[13].first_attested, Some(400)); // pertho
    assert_eq!(script.letters[21].first_attested, Some(400)); // ingwaz

    assert_eq!(script.letters[14].accepted_translit, vec!["R"]); // algiz
    assert_eq!(script.letters[21].accepted_translit, vec!["ng"]); // ingwaz

    assert_eq!(script.letters[8].variants[0].id, "elder.hagalaz.double-bar");
    assert_eq!(script.letters[8].variants[0].char.as_deref(), Some("ᚻ"));
    assert_eq!(script.letters[18].variants[0].id, "elder.ehwaz.pi");
    assert_eq!(script.letters[18].variants[0].char, None);

    // Check row orders (standard vs kylver).
    let std_order = script
        .row_orders
        .get("standard")
        .expect("standard row_order");
    let kylver_order = script.row_orders.get("kylver").expect("kylver row_order");
    assert_eq!(std_order.len(), 24);
    assert_eq!(kylver_order.len(), 24);
    assert_eq!(std_order[12], "elder.eihwaz");
    assert_eq!(std_order[13], "elder.pertho");
    assert_eq!(kylver_order[12], "elder.pertho");
    assert_eq!(kylver_order[13], "elder.eihwaz");
    assert_eq!(std_order[22], "elder.othala");
    assert_eq!(std_order[23], "elder.dagaz");
    assert_eq!(kylver_order[22], "elder.dagaz");
    assert_eq!(kylver_order[23], "elder.othala");

    // Check separators.
    let sep_chars: Vec<&str> = script.separators.iter().map(|s| s.char.as_str()).collect();
    assert_eq!(sep_chars, vec!["᛫", "᛬", "᛭"]);
}

#[cfg(feature = "authoring")]
mod authoring_script_tests {
    use wurda_alphabet::authoring::{
        AuthoringErrorKind, AuthoringInputs, compile_rule_pack_from_inputs, parse_script,
        parse_sounds,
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
    fn elder_futhark_and_sounds_pass_schema_and_unsourced_variants_fail() {
        let script = parse_script("scripts/elder-futhark.toml", VALID_SCRIPT).unwrap();
        assert_eq!(script.letter.len(), 24);
        let sounds = parse_sounds("sounds.toml", VALID_SOUNDS).unwrap();
        assert_eq!(sounds.sound.len(), 27);

        let unsourced_name = r#"
format_version = 1
id = "elder-futhark"
name = "Elder Futhark"
[[letter]]
id = "elder.fehu"
char = "ᚠ"
translit = "f"
sounds = ["f"]
names = [{ name = "*fehu", language = "gem-pro", source = "missing-source" }]
"#;
        let inputs = AuthoringInputs {
            sources: ("sources.toml", VALID_SOURCES),
            basis: ("basis.toml", VALID_BASIS),
            sounds: ("sounds.toml", VALID_SOUNDS),
            pairings: ("pairings.toml", VALID_PAIRINGS),
            scripts: &[("scripts/elder-futhark.toml", unsourced_name)],
            phonology: &[("phonology/gem-pro.wiktionary.toml", VALID_PHONOLOGY)],
            orthography: &[("orthography/elder-futhark.early.toml", VALID_ORTHOGRAPHY)],
            transliteration: &[("translit/elder-futhark.standard.toml", VALID_TRANSLIT)],
        };
        let err = compile_rule_pack_from_inputs("2026.12.2", &inputs).unwrap_err();
        assert_eq!(err.kind, AuthoringErrorKind::Integrity);
        assert_eq!(err.file, "scripts/elder-futhark.toml");
        assert!(err.field.contains("names[0].source"), "{err}");
    }
}
