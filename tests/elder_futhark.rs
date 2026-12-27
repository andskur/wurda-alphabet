//! Integration tests for the complete Elder Futhark 24-rune script and sound inventory.

use std::collections::{BTreeMap, BTreeSet};

use wurda_alphabet::{
    Alphabet, BUILTIN_RULE_PACK, Manner, Place, SegmentLength, SoundClass, SoundDef, VowelBackness,
    VowelHeight, YesNo,
};

#[test]
fn sounds_inventory_matches_all_27_ipa_entries_and_features() {
    let builtin = Alphabet::builtin();
    let by_id: BTreeMap<&str, &SoundDef> = builtin
        .sounds()
        .iter()
        .map(|s| (s.id.as_str(), s))
        .collect();
    assert_eq!(
        by_id.len(),
        33,
        "expected 27 v0.1 + 4 Younger Futhark + 1 Gothic + 1 Old English sounds"
    );

    let expected_vowels: &[(&str, &str, VowelHeight, VowelBackness, YesNo)] = &[
        ("a", "a", VowelHeight::Low, VowelBackness::Front, YesNo::No),
        ("e", "e", VowelHeight::Mid, VowelBackness::Front, YesNo::No),
        ("ɛ", "ɛ", VowelHeight::Mid, VowelBackness::Front, YesNo::No),
        ("i", "i", VowelHeight::High, VowelBackness::Front, YesNo::No),
        ("o", "o", VowelHeight::Mid, VowelBackness::Back, YesNo::Yes),
        ("u", "u", VowelHeight::High, VowelBackness::Back, YesNo::Yes),
    ];

    for (id, ipa, height, backness, round) in expected_vowels {
        let snd = by_id
            .get(id)
            .unwrap_or_else(|| panic!("missing vowel {id}"));
        assert_eq!(snd.ipa, *ipa);
        assert_eq!(snd.class, SoundClass::Vowel);
        assert_eq!(snd.height, Some(*height));
        assert_eq!(snd.backness, Some(*backness));
        assert_eq!(snd.round, Some(*round));
        assert_eq!(snd.length, Some(SegmentLength::Short));
        assert_eq!(snd.nasal, Some(YesNo::No));
        assert_eq!(snd.place, None);
        assert_eq!(snd.manner, None);
        assert_eq!(snd.voice, None);
        assert_eq!(snd.sources, vec!["ipa-handbook-1999"]);
    }

    let expected_consonants: &[(&str, &str, Place, Manner, YesNo)] = &[
        ("p", "p", Place::Labial, Manner::Stop, YesNo::No),
        ("t", "t", Place::Alveolar, Manner::Stop, YesNo::No),
        ("k", "k", Place::Velar, Manner::Stop, YesNo::No),
        ("b", "b", Place::Labial, Manner::Stop, YesNo::Yes),
        ("d", "d", Place::Alveolar, Manner::Stop, YesNo::Yes),
        ("g", "g", Place::Velar, Manner::Stop, YesNo::Yes),
        ("kʷ", "kʷ", Place::Labiovelar, Manner::Stop, YesNo::No),
        ("gʷ", "gʷ", Place::Labiovelar, Manner::Stop, YesNo::Yes),
        ("f", "ɸ", Place::Labial, Manner::Fricative, YesNo::No),
        ("θ", "θ", Place::Dental, Manner::Fricative, YesNo::No),
        ("x", "x", Place::Velar, Manner::Fricative, YesNo::No),
        ("xʷ", "xʷ", Place::Labiovelar, Manner::Fricative, YesNo::No),
        ("s", "s", Place::Alveolar, Manner::Fricative, YesNo::No),
        ("z", "z", Place::Alveolar, Manner::Fricative, YesNo::Yes),
        ("m", "m", Place::Labial, Manner::Nasal, YesNo::Yes),
        ("n", "n", Place::Alveolar, Manner::Nasal, YesNo::Yes),
        ("ŋ", "ŋ", Place::Velar, Manner::Nasal, YesNo::Yes),
        ("l", "l", Place::Alveolar, Manner::Lateral, YesNo::Yes),
        ("r", "r", Place::Alveolar, Manner::Rhotic, YesNo::Yes),
        ("j", "j", Place::Palatal, Manner::Approximant, YesNo::Yes),
        ("w", "w", Place::Labiovelar, Manner::Approximant, YesNo::Yes),
    ];

    for (id, ipa, place, manner, voice) in expected_consonants {
        let snd = by_id
            .get(id)
            .unwrap_or_else(|| panic!("missing consonant {id}"));
        assert_eq!(snd.ipa, *ipa);
        assert_eq!(snd.class, SoundClass::Consonant);
        assert_eq!(snd.place, Some(*place));
        assert_eq!(snd.manner, Some(*manner));
        assert_eq!(snd.voice, Some(*voice));
        assert_eq!(snd.length, Some(SegmentLength::Short));
        assert_eq!(snd.height, None);
        assert_eq!(snd.backness, None);
        assert_eq!(snd.round, None);
        assert_eq!(snd.nasal, None);
        assert_eq!(snd.sources, vec!["ipa-handbook-1999"]);
    }
}

#[test]
fn elder_futhark_has_all_24_runes_full_values_row_orders_and_sources() {
    let from_bytes = Alphabet::from_rule_pack(BUILTIN_RULE_PACK).unwrap();
    let builtin = Alphabet::builtin();
    assert_eq!(&from_bytes, builtin);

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

    let kj = builtin
        .sources()
        .iter()
        .find(|s| s.id == "kj")
        .expect("kj source present");
    assert_eq!(
        kj.publisher.as_deref(),
        Some("Vandenhoeck & Ruprecht, Göttingen")
    );

    let script = builtin
        .scripts()
        .iter()
        .find(|s| s.id == "elder-futhark")
        .expect("elder-futhark script present");
    assert_eq!(script.letters.len(), 24);

    struct ExpectedLetter<'a> {
        id: &'a str,
        ch: &'a str,
        translit: &'a str,
        accepted_translit: &'a [&'a str],
        aett: u8,
        sounds: &'a [&'a str],
        disputed: bool,
        first_attested: Option<i32>,
        names: &'a [(&'a str, &'a str, &'a str, bool)],
        sources: &'a [&'a str],
    }

    const STD_SOURCES: &[&str] = &["wikipedia-elder-futhark", "unicode-runic"];
    const EIHWAZ_SOURCES: &[&str] = &[
        "wikipedia-elder-futhark",
        "wikipedia-eihwaz",
        "unicode-runic",
    ];

    let expected: &[ExpectedLetter<'_>] = &[
        ExpectedLetter {
            id: "elder.fehu",
            ch: "ᚠ",
            translit: "f",
            accepted_translit: &[],
            aett: 1,
            sounds: &["f"],
            disputed: false,
            first_attested: None,
            names: &[("*fehu", "gem-pro", "wikipedia-elder-futhark", false)],
            sources: STD_SOURCES,
        },
        ExpectedLetter {
            id: "elder.uruz",
            ch: "ᚢ",
            translit: "u",
            accepted_translit: &[],
            aett: 1,
            sounds: &["u"],
            disputed: false,
            first_attested: None,
            names: &[("*ūruz", "gem-pro", "wikipedia-elder-futhark", true)],
            sources: STD_SOURCES,
        },
        ExpectedLetter {
            id: "elder.thurisaz",
            ch: "ᚦ",
            translit: "þ",
            accepted_translit: &[],
            aett: 1,
            sounds: &["θ"],
            disputed: false,
            first_attested: None,
            names: &[("*þurisaz", "gem-pro", "wikipedia-elder-futhark", true)],
            sources: STD_SOURCES,
        },
        ExpectedLetter {
            id: "elder.ansuz",
            ch: "ᚨ",
            translit: "a",
            accepted_translit: &[],
            aett: 1,
            sounds: &["a"],
            disputed: false,
            first_attested: None,
            names: &[("*ansuz", "gem-pro", "wikipedia-elder-futhark", false)],
            sources: STD_SOURCES,
        },
        ExpectedLetter {
            id: "elder.raido",
            ch: "ᚱ",
            translit: "r",
            accepted_translit: &[],
            aett: 1,
            sounds: &["r"],
            disputed: false,
            first_attested: None,
            names: &[("*raidō", "gem-pro", "wikipedia-elder-futhark", false)],
            sources: STD_SOURCES,
        },
        ExpectedLetter {
            id: "elder.kaunan",
            ch: "ᚲ",
            translit: "k",
            accepted_translit: &[],
            aett: 1,
            sounds: &["k"],
            disputed: false,
            first_attested: None,
            names: &[("*kauną", "gem-pro", "wikipedia-elder-futhark", true)],
            sources: STD_SOURCES,
        },
        ExpectedLetter {
            id: "elder.gebo",
            ch: "ᚷ",
            translit: "g",
            accepted_translit: &[],
            aett: 1,
            sounds: &["g"],
            disputed: false,
            first_attested: None,
            names: &[("*gebō", "gem-pro", "wikipedia-elder-futhark", false)],
            sources: STD_SOURCES,
        },
        ExpectedLetter {
            id: "elder.wunjo",
            ch: "ᚹ",
            translit: "w",
            accepted_translit: &[],
            aett: 1,
            sounds: &["w"],
            disputed: false,
            first_attested: None,
            names: &[("*wunjō", "gem-pro", "wikipedia-elder-futhark", false)],
            sources: STD_SOURCES,
        },
        ExpectedLetter {
            id: "elder.hagalaz",
            ch: "ᚺ",
            translit: "h",
            accepted_translit: &[],
            aett: 2,
            sounds: &["x"],
            disputed: false,
            first_attested: None,
            names: &[("*hagalaz", "gem-pro", "wikipedia-elder-futhark", false)],
            sources: STD_SOURCES,
        },
        ExpectedLetter {
            id: "elder.naudiz",
            ch: "ᚾ",
            translit: "n",
            accepted_translit: &[],
            aett: 2,
            sounds: &["n"],
            disputed: false,
            first_attested: None,
            names: &[("*naudiz", "gem-pro", "wikipedia-elder-futhark", false)],
            sources: STD_SOURCES,
        },
        ExpectedLetter {
            id: "elder.isaz",
            ch: "ᛁ",
            translit: "i",
            accepted_translit: &[],
            aett: 2,
            sounds: &["i"],
            disputed: false,
            first_attested: None,
            names: &[("*īsaz", "gem-pro", "wikipedia-elder-futhark", false)],
            sources: STD_SOURCES,
        },
        ExpectedLetter {
            id: "elder.jera",
            ch: "ᛃ",
            translit: "j",
            accepted_translit: &[],
            aett: 2,
            sounds: &["j"],
            disputed: false,
            first_attested: None,
            names: &[("*jēra-", "gem-pro", "wikipedia-elder-futhark", false)],
            sources: STD_SOURCES,
        },
        ExpectedLetter {
            id: "elder.eihwaz",
            ch: "ᛇ",
            translit: "ï",
            accepted_translit: &[],
            aett: 2,
            sounds: &[],
            disputed: true,
            first_attested: Some(400),
            names: &[
                ("*ī(h)waz", "gem-pro", "wikipedia-eihwaz", true),
                ("*ē₂haz", "gem-pro", "wikipedia-eihwaz", true),
            ],
            sources: EIHWAZ_SOURCES,
        },
        ExpectedLetter {
            id: "elder.pertho",
            ch: "ᛈ",
            translit: "p",
            accepted_translit: &[],
            aett: 2,
            sounds: &["p"],
            disputed: false,
            first_attested: Some(400),
            names: &[("*perþō", "gem-pro", "wikipedia-elder-futhark", true)],
            sources: STD_SOURCES,
        },
        ExpectedLetter {
            id: "elder.algiz",
            ch: "ᛉ",
            translit: "z",
            accepted_translit: &["R"],
            aett: 2,
            sounds: &["z"],
            disputed: false,
            first_attested: None,
            names: &[("*algiz", "gem-pro", "wikipedia-elder-futhark", true)],
            sources: STD_SOURCES,
        },
        ExpectedLetter {
            id: "elder.sowilo",
            ch: "ᛊ",
            translit: "s",
            accepted_translit: &[],
            aett: 2,
            sounds: &["s"],
            disputed: false,
            first_attested: None,
            names: &[("*sōwilō", "gem-pro", "wikipedia-elder-futhark", false)],
            sources: STD_SOURCES,
        },
        ExpectedLetter {
            id: "elder.tiwaz",
            ch: "ᛏ",
            translit: "t",
            accepted_translit: &[],
            aett: 3,
            sounds: &["t"],
            disputed: false,
            first_attested: None,
            names: &[("*tīwaz", "gem-pro", "wikipedia-elder-futhark", false)],
            sources: STD_SOURCES,
        },
        ExpectedLetter {
            id: "elder.berkanan",
            ch: "ᛒ",
            translit: "b",
            accepted_translit: &[],
            aett: 3,
            sounds: &["b"],
            disputed: false,
            first_attested: None,
            names: &[("*berkanan", "gem-pro", "wikipedia-elder-futhark", false)],
            sources: STD_SOURCES,
        },
        ExpectedLetter {
            id: "elder.ehwaz",
            ch: "ᛖ",
            translit: "e",
            accepted_translit: &[],
            aett: 3,
            sounds: &["e", "ɛ"],
            disputed: false,
            first_attested: None,
            names: &[("*ehwaz", "gem-pro", "wikipedia-elder-futhark", false)],
            sources: STD_SOURCES,
        },
        ExpectedLetter {
            id: "elder.mannaz",
            ch: "ᛗ",
            translit: "m",
            accepted_translit: &[],
            aett: 3,
            sounds: &["m"],
            disputed: false,
            first_attested: None,
            names: &[("*mannaz", "gem-pro", "wikipedia-elder-futhark", false)],
            sources: STD_SOURCES,
        },
        ExpectedLetter {
            id: "elder.laguz",
            ch: "ᛚ",
            translit: "l",
            accepted_translit: &[],
            aett: 3,
            sounds: &["l"],
            disputed: false,
            first_attested: None,
            names: &[("*laguz", "gem-pro", "wikipedia-elder-futhark", true)],
            sources: STD_SOURCES,
        },
        ExpectedLetter {
            id: "elder.ingwaz",
            ch: "ᛜ",
            translit: "ŋ",
            accepted_translit: &["ng"],
            aett: 3,
            sounds: &["ŋ"],
            disputed: false,
            first_attested: Some(400),
            names: &[("*ingwaz", "gem-pro", "wikipedia-elder-futhark", false)],
            sources: STD_SOURCES,
        },
        ExpectedLetter {
            id: "elder.othala",
            ch: "ᛟ",
            translit: "o",
            accepted_translit: &[],
            aett: 3,
            sounds: &["o"],
            disputed: false,
            first_attested: None,
            names: &[("*ōþala-", "gem-pro", "wikipedia-elder-futhark", false)],
            sources: STD_SOURCES,
        },
        ExpectedLetter {
            id: "elder.dagaz",
            ch: "ᛞ",
            translit: "d",
            accepted_translit: &[],
            aett: 3,
            sounds: &["d"],
            disputed: false,
            first_attested: None,
            names: &[("*dagaz", "gem-pro", "wikipedia-elder-futhark", false)],
            sources: STD_SOURCES,
        },
    ];

    for (idx, exp) in expected.iter().enumerate() {
        let letter = &script.letters[idx];
        assert_eq!(letter.id, exp.id);
        assert_eq!(letter.char.as_deref(), Some(exp.ch));
        assert_eq!(letter.translit, exp.translit);
        assert_eq!(letter.accepted_translit, exp.accepted_translit);
        assert_eq!(letter.aett, Some(exp.aett));
        assert_eq!(letter.sounds, exp.sounds);
        assert_eq!(letter.disputed, exp.disputed);
        assert_eq!(letter.first_attested, exp.first_attested);
        assert_eq!(letter.sources, exp.sources);
        assert_eq!(letter.names.len(), exp.names.len());
        for (n_idx, (n_text, n_lang, n_src, n_uncertain)) in exp.names.iter().enumerate() {
            let name = &letter.names[n_idx];
            assert_eq!(name.name, *n_text);
            assert_eq!(name.language, *n_lang);
            assert_eq!(name.source, *n_src);
            assert_eq!(name.uncertain, *n_uncertain);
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

    // Check variants explicitly (description only on hagalaz.double-bar; no code point on ehwaz.pi).
    let hag_var = &script.letters[8].variants[0];
    assert_eq!(hag_var.id, "elder.hagalaz.double-bar");
    assert_eq!(hag_var.char.as_deref(), Some("ᚻ"));
    assert_eq!(hag_var.note, None);
    assert!(hag_var.description.is_some());
    assert_eq!(hag_var.region.as_deref(), Some("Continental"));
    assert_eq!(hag_var.source, "wikipedia-haglaz");

    let ehw_var = &script.letters[18].variants[0];
    assert_eq!(ehw_var.id, "elder.ehwaz.pi");
    assert_eq!(ehw_var.char, None);
    assert_eq!(ehw_var.period.as_deref(), Some("before 5th century"));
    assert_eq!(ehw_var.source, "wikipedia-elder-futhark");

    // Check complete 24-item row orders (standard vs kylver).
    let expected_standard: Vec<&str> = expected.iter().map(|e| e.id).collect();
    let expected_kylver = vec![
        "elder.fehu",
        "elder.uruz",
        "elder.thurisaz",
        "elder.ansuz",
        "elder.raido",
        "elder.kaunan",
        "elder.gebo",
        "elder.wunjo",
        "elder.hagalaz",
        "elder.naudiz",
        "elder.isaz",
        "elder.jera",
        "elder.pertho",
        "elder.eihwaz",
        "elder.algiz",
        "elder.sowilo",
        "elder.tiwaz",
        "elder.berkanan",
        "elder.ehwaz",
        "elder.mannaz",
        "elder.laguz",
        "elder.ingwaz",
        "elder.dagaz",
        "elder.othala",
    ];
    assert_eq!(
        script
            .row_orders
            .get("standard")
            .expect("standard row_order"),
        &expected_standard
    );
    assert_eq!(
        script.row_orders.get("kylver").expect("kylver row_order"),
        &expected_kylver
    );

    // Check separators.
    let sep_pairs: Vec<(&str, &str)> = script
        .separators
        .iter()
        .map(|s| (s.id.as_str(), s.char.as_str()))
        .collect();
    assert_eq!(
        sep_pairs,
        vec![("single-dot", "᛫"), ("double-dot", "᛬"), ("cross", "᛭")]
    );
}

#[cfg(feature = "authoring")]
mod authoring_script_tests {
    use wurda_alphabet::authoring::{
        AuthoringErrorKind, AuthoringInputs, FileKind, compile_rule_pack_from_inputs, parse_script,
        parse_sounds, validate_toml_against_schema,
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
    fn elder_futhark_and_sounds_validate_and_unsourced_entries_fail() {
        let script = parse_script("scripts/elder-futhark.toml", VALID_SCRIPT).unwrap();
        assert_eq!(script.letter.len(), 24);
        let sounds = parse_sounds("sounds.toml", VALID_SOUNDS).unwrap();
        assert_eq!(sounds.sound.len(), 33);

        // 1. Schema rejects missing letter-level `sources`.
        let missing_letter_sources = r#"
format_version = 1
id = "elder-futhark"
name = "Elder Futhark"
[[letter]]
id = "elder.fehu"
char = "ᚠ"
translit = "f"
sounds = ["f"]
names = [{ name = "*fehu", language = "gem-pro", source = "wikipedia-elder-futhark" }]
"#;
        let schema_err = validate_toml_against_schema(
            FileKind::Script,
            "scripts/elder-futhark.toml",
            missing_letter_sources,
        )
        .unwrap_err();
        assert_eq!(schema_err.kind, AuthoringErrorKind::SchemaValidation);
        assert!(schema_err.field.contains("sources"), "{schema_err}");

        // 2. Schema rejects missing variant `source`.
        let missing_variant_source = r#"
format_version = 1
id = "elder-futhark"
name = "Elder Futhark"
[[letter]]
id = "elder.hagalaz"
char = "ᚺ"
translit = "h"
sounds = ["x"]
names = [{ name = "*hagalaz", language = "gem-pro", source = "wikipedia-elder-futhark" }]
sources = ["wikipedia-elder-futhark"]
variants = [{ id = "elder.hagalaz.double-bar", char = "ᚻ", description = "Double-bar" }]
"#;
        let var_err = validate_toml_against_schema(
            FileKind::Script,
            "scripts/elder-futhark.toml",
            missing_variant_source,
        )
        .unwrap_err();
        assert_eq!(var_err.kind, AuthoringErrorKind::SchemaValidation);
        assert!(var_err.field.contains("source"), "{var_err}");

        // 3. Integrity rejects letter name citing an unknown source.
        let unknown_name_source = r#"
format_version = 1
id = "elder-futhark"
name = "Elder Futhark"
[[letter]]
id = "elder.fehu"
char = "ᚠ"
translit = "f"
sounds = ["f"]
names = [{ name = "*fehu", language = "gem-pro", source = "missing-source" }]
sources = ["wikipedia-elder-futhark"]
"#;
        let inputs = AuthoringInputs {
            sources: ("sources.toml", VALID_SOURCES),
            basis: ("basis.toml", VALID_BASIS),
            sounds: ("sounds.toml", VALID_SOUNDS),
            pairings: ("pairings.toml", VALID_PAIRINGS),
            scripts: &[("scripts/elder-futhark.toml", unknown_name_source)],
            phonology: &[("phonology/gem-pro.wiktionary.toml", VALID_PHONOLOGY)],
            orthography: &[("orthography/elder-futhark.early.toml", VALID_ORTHOGRAPHY)],
            transliteration: &[("translit/elder-futhark.standard.toml", VALID_TRANSLIT)],
        };
        let err = compile_rule_pack_from_inputs("2026.12.2", &inputs).unwrap_err();
        assert_eq!(err.kind, AuthoringErrorKind::Integrity);
        assert_eq!(err.file, "scripts/elder-futhark.toml");
        assert!(err.field.contains("names[0].source"), "{err}");

        // 4. Integrity rejects letter-level `sources` citing an unknown source.
        let unknown_letter_source = r#"
format_version = 1
id = "elder-futhark"
name = "Elder Futhark"
[[letter]]
id = "elder.fehu"
char = "ᚠ"
translit = "f"
sounds = ["f"]
names = [{ name = "*fehu", language = "gem-pro", source = "wikipedia-elder-futhark" }]
sources = ["missing-source"]
"#;
        let inputs = AuthoringInputs {
            sources: ("sources.toml", VALID_SOURCES),
            basis: ("basis.toml", VALID_BASIS),
            sounds: ("sounds.toml", VALID_SOUNDS),
            pairings: ("pairings.toml", VALID_PAIRINGS),
            scripts: &[("scripts/elder-futhark.toml", unknown_letter_source)],
            phonology: &[("phonology/gem-pro.wiktionary.toml", VALID_PHONOLOGY)],
            orthography: &[("orthography/elder-futhark.early.toml", VALID_ORTHOGRAPHY)],
            transliteration: &[("translit/elder-futhark.standard.toml", VALID_TRANSLIT)],
        };
        let err = compile_rule_pack_from_inputs("2026.12.2", &inputs).unwrap_err();
        assert_eq!(err.kind, AuthoringErrorKind::Integrity);
        assert_eq!(err.file, "scripts/elder-futhark.toml");
        assert!(err.field.contains("sources[0]"), "{err}");

        // 5. Integrity rejects a sound citing an unknown source.
        let unknown_sound_source = r#"
format_version = 1
[[sound]]
id = "a"
ipa = "a"
class = "vowel"
height = "low"
backness = "front"
round = "no"
length = "short"
nasal = "no"
sources = ["missing-source"]

[[sound]]
id = "x"
ipa = "x"
class = "consonant"
place = "velar"
manner = "fricative"
voice = "no"
length = "short"
sources = ["ipa-handbook-1999"]
"#;
        let starter_script = r#"
format_version = 1
id = "elder-futhark"
name = "Elder Futhark"
[[letter]]
id = "elder.ansuz"
char = "ᚨ"
translit = "a"
sounds = ["a"]
names = [{ name = "*ansuz", language = "gem-pro", source = "wikipedia-elder-futhark" }]
sources = ["wikipedia-elder-futhark"]
[[letter]]
id = "elder.hagalaz"
char = "ᚺ"
translit = "h"
sounds = ["x"]
names = [{ name = "*hagalaz", language = "gem-pro", source = "wikipedia-elder-futhark" }]
sources = ["wikipedia-elder-futhark"]
"#;
        let starter_translit = r#"
format_version = 1
id = "elder-futhark.standard"
version = "1.0.0"
script = "elder-futhark"
[[mapping]]
letter = "elder.ansuz"
output = "a"
[[mapping]]
letter = "elder.hagalaz"
output = "h"
"#;
        let inputs = AuthoringInputs {
            sources: ("sources.toml", VALID_SOURCES),
            basis: ("basis.toml", VALID_BASIS),
            sounds: ("sounds.toml", unknown_sound_source),
            pairings: ("pairings.toml", VALID_PAIRINGS),
            scripts: &[("scripts/elder-futhark.toml", starter_script)],
            phonology: &[("phonology/gem-pro.wiktionary.toml", VALID_PHONOLOGY)],
            orthography: &[("orthography/elder-futhark.early.toml", VALID_ORTHOGRAPHY)],
            transliteration: &[("translit/elder-futhark.standard.toml", starter_translit)],
        };
        let err = compile_rule_pack_from_inputs("2026.12.2", &inputs).unwrap_err();
        assert_eq!(err.kind, AuthoringErrorKind::Integrity);
        assert_eq!(err.file, "sounds.toml");
        assert!(err.field.contains("sound[0].sources[0]"), "{err}");
    }
}
