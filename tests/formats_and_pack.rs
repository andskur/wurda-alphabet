//! Integration tests for SF-361: file formats, JSON Schemas, rule pack binary codec, and loader.

use wurda_alphabet::{
    Alphabet, AlphabetError, BasisKind, Direction, RULE_PACK_FORMAT_MAJOR, RULE_PACK_MAGIC,
    Separator, Span,
};

#[test]
fn builtin_pack_loads_and_exposes_starter_metadata() {
    let alpha = Alphabet::builtin();
    assert_eq!(alpha.rule_pack_version(), "2026.12.1");
    assert_eq!(alpha.format_version(), (RULE_PACK_FORMAT_MAJOR, 0));

    let scripts = alpha.scripts();
    assert_eq!(scripts.len(), 1);
    assert_eq!(scripts[0].id, "elder-futhark");
    assert_eq!(scripts[0].name, "Elder Futhark");
    assert_eq!(scripts[0].letters.len(), 2);
    assert_eq!(scripts[0].letters[0].id, "elder.ansuz");
    assert_eq!(scripts[0].letters[1].id, "elder.hagalaz");

    let pairings = alpha.pairings();
    assert_eq!(pairings.len(), 1);
    assert_eq!(pairings[0].id, "gem-pro.elder-futhark");
    assert_eq!(pairings[0].phonology.id, "gem-pro.wiktionary");
    assert_eq!(pairings[0].orthography.id, "elder-futhark.early");
    assert_eq!(pairings[0].transliteration.id, "elder-futhark.standard");
    assert_eq!(pairings[0].basis.kind, BasisKind::Convention);
    assert_eq!(pairings[0].defaults.separator, Separator::None);
    assert_eq!(pairings[0].defaults.direction, Direction::Ltr);
    assert_eq!(pairings[0].defaults.max_alternatives, 4);

    assert!(std::ptr::eq(alpha, Alphabet::builtin()));
}

#[test]
fn error_codes_match_specification() {
    let cases = [
        (
            AlphabetError::UnknownPairing { id: "x".into() },
            "unknown_pairing",
        ),
        (
            AlphabetError::UnknownScript { id: "x".into() },
            "unknown_script",
        ),
        (AlphabetError::EmptyInput, "empty_input"),
        (
            AlphabetError::InputTooLong {
                field: "text".into(),
                limit: 256,
            },
            "input_too_long",
        ),
        (
            AlphabetError::UnmappedInput {
                character: '?',
                span: Span::new(0, 1),
            },
            "unmapped_input",
        ),
        (
            AlphabetError::UnmappedSound {
                sound: "a".into(),
                span: Span::new(0, 1),
                profile: "p".into(),
            },
            "unmapped_sound",
        ),
        (
            AlphabetError::UnknownCharacter {
                character: 'x',
                span: Span::new(0, 1),
            },
            "unknown_character",
        ),
        (
            AlphabetError::RulePack {
                detail: "bad".into(),
            },
            "rule_pack",
        ),
    ];

    for (err, expected_code) in cases {
        assert_eq!(err.code(), expected_code);
        assert!(err.to_string().contains(expected_code));
    }
}

#[test]
fn invalid_rule_packs_are_rejected_with_field_detail() {
    let empty_err = Alphabet::from_rule_pack(&[]).unwrap_err();
    assert_eq!(empty_err.code(), "rule_pack");
    assert!(empty_err.to_string().contains("magic"));

    let bad_magic = b"BADMAGIC\x01\x00\x00\x00";
    let magic_err = Alphabet::from_rule_pack(bad_magic).unwrap_err();
    assert_eq!(magic_err.code(), "rule_pack");
    assert!(magic_err.to_string().contains("magic"));

    let mut unsupported_major = Vec::new();
    unsupported_major.extend_from_slice(RULE_PACK_MAGIC);
    unsupported_major.extend_from_slice(&2u16.to_le_bytes());
    unsupported_major.extend_from_slice(&0u16.to_le_bytes());
    let major_err = Alphabet::from_rule_pack(&unsupported_major).unwrap_err();
    assert_eq!(major_err.code(), "rule_pack");
    assert!(major_err.to_string().contains("format_major"));

    let mut bad_ver_len = Vec::new();
    bad_ver_len.extend_from_slice(RULE_PACK_MAGIC);
    bad_ver_len.extend_from_slice(&RULE_PACK_FORMAT_MAJOR.to_le_bytes());
    bad_ver_len.extend_from_slice(&0u16.to_le_bytes());
    bad_ver_len.extend_from_slice(&0u16.to_le_bytes());
    let ver_err = Alphabet::from_rule_pack(&bad_ver_len).unwrap_err();
    assert_eq!(ver_err.code(), "rule_pack");
    assert!(ver_err.to_string().contains("content_version_len"));

    let mut bad_utf8 = Vec::new();
    bad_utf8.extend_from_slice(RULE_PACK_MAGIC);
    bad_utf8.extend_from_slice(&RULE_PACK_FORMAT_MAJOR.to_le_bytes());
    bad_utf8.extend_from_slice(&0u16.to_le_bytes());
    bad_utf8.extend_from_slice(&2u16.to_le_bytes());
    bad_utf8.extend_from_slice(&[0xFF, 0xFE]);
    let utf8_err = Alphabet::from_rule_pack(&bad_utf8).unwrap_err();
    assert_eq!(utf8_err.code(), "rule_pack");
    assert!(utf8_err.to_string().contains("content_version"));
}

#[cfg(feature = "authoring")]
mod authoring_tests {
    use std::path::PathBuf;

    use sha2::{Digest, Sha256};
    use wurda_alphabet::authoring::{
        AuthoringErrorKind, AuthoringInputs, FileKind, compile_rule_pack_from_dir,
        compile_rule_pack_from_inputs, parse_basis, parse_orthography, parse_pairings,
        parse_phonology, parse_script, parse_sounds, parse_sources, parse_translit,
        validate_toml_against_schema,
    };
    use wurda_alphabet::{
        Alphabet, RULE_PACK_FORMAT_MAJOR, RULE_PACK_MAGIC, RuleAction, SegmentPattern,
        SegmentReplacement, Separator,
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
    fn all_starter_data_files_validate_and_parse() {
        assert_eq!(
            parse_sources("sources.toml", VALID_SOURCES)
                .unwrap()
                .format_version,
            1
        );
        assert_eq!(
            parse_basis("basis.toml", VALID_BASIS)
                .unwrap()
                .format_version,
            1
        );
        assert_eq!(
            parse_sounds("sounds.toml", VALID_SOUNDS)
                .unwrap()
                .format_version,
            1
        );
        assert_eq!(
            parse_script("elder-futhark.toml", VALID_SCRIPT).unwrap().id,
            "elder-futhark"
        );
        assert_eq!(
            parse_phonology("gem-pro.wiktionary.toml", VALID_PHONOLOGY)
                .unwrap()
                .id,
            "gem-pro.wiktionary"
        );
        assert_eq!(
            parse_orthography("elder-futhark.early.toml", VALID_ORTHOGRAPHY)
                .unwrap()
                .id,
            "elder-futhark.early"
        );
        assert_eq!(
            parse_translit("elder-futhark.standard.toml", VALID_TRANSLIT)
                .unwrap()
                .id,
            "elder-futhark.standard"
        );
        assert_eq!(
            parse_pairings("pairings.toml", VALID_PAIRINGS)
                .unwrap()
                .pairing[0]
                .id,
            "gem-pro.elder-futhark"
        );
    }

    #[test]
    fn invalid_files_fail_naming_offending_field() {
        let cases: &[(&str, FileKind, &str, &str)] = &[
            (
                "sources missing reference",
                FileKind::Sources,
                r#"
format_version = 1
[[source]]
id = "s1"
title = "Title"
"#,
                "reference",
            ),
            (
                "sources wrong format_version",
                FileKind::Sources,
                r#"
format_version = 2
[[source]]
id = "s1"
title = "Title"
reference = "Ref"
"#,
                "format_version",
            ),
            (
                "basis missing text",
                FileKind::Basis,
                r#"
format_version = 1
[[basis]]
id = "b1"
"#,
                "text",
            ),
            (
                "sounds vowel missing height",
                FileKind::Sounds,
                r#"
format_version = 1
[[sound]]
id = "a"
ipa = "a"
class = "vowel"
backness = "central"
round = "no"
"#,
                "height",
            ),
            (
                "sounds consonant invalid manner",
                FileKind::Sounds,
                r#"
format_version = 1
[[sound]]
id = "t"
ipa = "t"
class = "consonant"
place = "alveolar"
manner = "click"
voice = "no"
"#,
                "manner",
            ),
            (
                "script letter missing translit",
                FileKind::Script,
                r#"
format_version = 1
id = "elder-futhark"
name = "Elder Futhark"
[[letter]]
id = "elder.ansuz"
char = "ᚨ"
sounds = ["a"]
names = [{ name = "*ansuz", language = "gem-pro", source = "wikipedia-elder-futhark" }]
"#,
                "translit",
            ),
            (
                "script unknown extra property",
                FileKind::Script,
                r#"
format_version = 1
id = "elder-futhark"
name = "Elder Futhark"
unexpected_key = true
[[letter]]
id = "elder.ansuz"
char = "ᚨ"
translit = "a"
sounds = ["a"]
names = [{ name = "*ansuz", language = "gem-pro", source = "wikipedia-elder-futhark" }]
"#,
                "unexpected_key",
            ),
            (
                "phonology bad version",
                FileKind::Phonology,
                r#"
format_version = 1
id = "gem-pro.wiktionary"
version = "v1"
language = "gem-pro"
notation = "wiktionary"
[normalise]
[[segment]]
notation = "a"
sound = "a"
"#,
                "version",
            ),
            (
                "orthography invalid mode",
                FileKind::Orthography,
                r#"
format_version = 1
id = "elder-futhark.early"
version = "1.0.0"
script = "elder-futhark"
period = { from = 150, to = 500 }
[[rule]]
id = "eld.test"
stage = "cluster"
note = "Note"
match = [{ sound = "a" }]
action = "delete"
mode = "sometimes"
status = "attested"
sources = ["rundata"]
"#,
                "mode",
            ),
            (
                "translit missing output",
                FileKind::Translit,
                r#"
format_version = 1
id = "elder-futhark.standard"
version = "1.0.0"
script = "elder-futhark"
[[mapping]]
letter = "elder.ansuz"
"#,
                "output",
            ),
            (
                "pairings max_alternatives over cap",
                FileKind::Pairings,
                r#"
format_version = 1
[[pairing]]
id = "p1"
phonology = "gem-pro.wiktionary"
orthography = "elder-futhark.early"
transliteration = "elder-futhark.standard"
basis = { kind = "convention", text_id = "basis.gem-pro.elder-futhark" }
defaults = { separator = "none", direction = "ltr", max_alternatives = 99 }
"#,
                "max_alternatives",
            ),
        ];

        for (label, kind, src, expected_field) in cases {
            let err = validate_toml_against_schema(*kind, label, src).unwrap_err();
            assert_eq!(err.kind, AuthoringErrorKind::SchemaValidation, "{label}");
            assert!(
                err.field.contains(expected_field),
                "{label}: expected field '{expected_field}', got '{}' ({err})",
                err.field
            );
            assert!(
                err.to_string().contains(expected_field),
                "{label}: Display '{err}' did not name '{expected_field}'"
            );
        }
    }

    #[test]
    fn integrity_errors_name_offending_field() {
        let bad_pairings = r#"
format_version = 1
[[pairing]]
id = "gem-pro.elder-futhark"
phonology = "missing.phonology"
orthography = "elder-futhark.early"
transliteration = "elder-futhark.standard"
basis = { kind = "convention", text_id = "basis.gem-pro.elder-futhark" }
defaults = { separator = "none", direction = "ltr", max_alternatives = 4 }
"#;
        let inputs = AuthoringInputs {
            sources: ("sources.toml", VALID_SOURCES),
            basis: ("basis.toml", VALID_BASIS),
            sounds: ("sounds.toml", VALID_SOUNDS),
            pairings: ("pairings.toml", bad_pairings),
            scripts: &[("scripts/elder-futhark.toml", VALID_SCRIPT)],
            phonology: &[("phonology/gem-pro.wiktionary.toml", VALID_PHONOLOGY)],
            orthography: &[("orthography/elder-futhark.early.toml", VALID_ORTHOGRAPHY)],
            transliteration: &[("translit/elder-futhark.standard.toml", VALID_TRANSLIT)],
        };
        let err = compile_rule_pack_from_inputs("2026.12.1", &inputs).unwrap_err();
        assert_eq!(err.kind, AuthoringErrorKind::Integrity);
        assert!(err.field.contains("phonology"), "got {}", err.field);
    }

    #[test]
    fn rule_pack_round_trips_all_rule_actions_and_is_deterministic() {
        let rich_orthography = r##"
format_version = 1
id = "elder-futhark.early"
version = "1.0.0"
script = "elder-futhark"
period = { from = 150, to = 500 }

[[rule]]
id = "eld.length"
stage = "feature"
note = "Long vowels shorten."
match = [{ class = "vowel", length = ["long", "overlong"] }]
action = { set = { length = "short" } }
mode = "always"
status = "attested"
sources = ["jhsl-2015-0004"]

[[rule]]
id = "eld.boundary-insert"
stage = "cluster"
note = "Test boundary match and replace/insert variants."
left = ["#"]
match = [{ any_of = [{ sound = "a" }, { sound = "x" }] }]
action = { replace = { letters = ["elder.ansuz"] } }
mode = "default"
status = "convention"
sources = ["rundata"]
read = [{ sounds = ["a"], note = "inverse" }]

[[rule]]
id = "eld.insert-before"
stage = "letter"
note = "Insert before test."
match = [{ letter = "elder.hagalaz" }]
action = { insert_before = { letters = ["elder.ansuz"] } }
mode = "variant"
status = "convention"
sources = ["rundata"]

[[rule]]
id = "eld.insert-after"
stage = "separator"
note = "Insert after test."
match = ["+"]
action = { insert_after = { separator = "single-dot" } }
mode = "always"
status = "attested"
sources = ["rundata"]

[[rule]]
id = "eld.delete"
stage = "cluster"
note = "Delete test."
match = [{ sound = "x" }]
action = "delete"
mode = "default"
status = "attested"
sources = ["rundata"]
"##;

        let inputs_a = AuthoringInputs {
            sources: ("sources.toml", VALID_SOURCES),
            basis: ("basis.toml", VALID_BASIS),
            sounds: ("sounds.toml", VALID_SOUNDS),
            pairings: ("pairings.toml", VALID_PAIRINGS),
            scripts: &[("scripts/elder-futhark.toml", VALID_SCRIPT)],
            phonology: &[("phonology/gem-pro.wiktionary.toml", VALID_PHONOLOGY)],
            orthography: &[("orthography/elder-futhark.early.toml", rich_orthography)],
            transliteration: &[("translit/elder-futhark.standard.toml", VALID_TRANSLIT)],
        };
        let pack_a = compile_rule_pack_from_inputs("2026.12.2", &inputs_a).unwrap();
        let pack_b = compile_rule_pack_from_inputs("2026.12.2", &inputs_a).unwrap();
        assert_eq!(pack_a, pack_b, "compiled rule pack must be deterministic");

        let alpha = Alphabet::from_rule_pack(&pack_a).unwrap();
        assert_eq!(alpha.rule_pack_version(), "2026.12.2");
        let rules = &alpha.orthography_profiles()[0].rule;
        assert_eq!(rules.len(), 5);
        assert!(matches!(rules[0].action, RuleAction::Set(_)));
        assert!(matches!(
            rules[1].action,
            RuleAction::Replace(SegmentReplacement::Letters(_))
        ));
        assert!(matches!(rules[1].left[0], SegmentPattern::Boundary(_)));
        assert!(matches!(rules[2].action, RuleAction::InsertBefore(_)));
        assert!(matches!(
            rules[3].action,
            RuleAction::InsertAfter(SegmentReplacement::Separator(Separator::SingleDot))
        ));
        assert!(matches!(rules[4].action, RuleAction::Delete));

        // Verify compatible minor version loads cleanly.
        let mut newer_minor = pack_a.clone();
        newer_minor[10..12].copy_from_slice(&5u16.to_le_bytes());
        let alpha_minor = Alphabet::from_rule_pack(&newer_minor).unwrap();
        assert_eq!(alpha_minor.format_version(), (RULE_PACK_FORMAT_MAJOR, 5));

        // Verify hash mismatch fails.
        let mut corrupted_hash = pack_a.clone();
        let last = corrupted_hash.len() - 1;
        corrupted_hash[last] ^= 0xFF;
        let hash_err = Alphabet::from_rule_pack(&corrupted_hash).unwrap_err();
        assert_eq!(hash_err.code(), "rule_pack");
        assert!(hash_err.to_string().contains("payload_sha256"));

        // Verify truncated payload fails.
        let truncated = &pack_a[..pack_a.len() - 3];
        let trunc_err = Alphabet::from_rule_pack(truncated).unwrap_err();
        assert_eq!(trunc_err.code(), "rule_pack");
        assert!(trunc_err.to_string().contains("payload"));

        // Verify trailing bytes fail.
        let mut with_trailing = pack_a.clone();
        with_trailing.push(0);
        let trail_err = Alphabet::from_rule_pack(&with_trailing).unwrap_err();
        assert_eq!(trail_err.code(), "rule_pack");
        assert!(trail_err.to_string().contains("payload"));

        // Verify corrupt postcard payload with valid SHA-256 fails at decode.
        let version = b"2026.12.2";
        let garbage = b"not-valid-postcard";
        let digest = Sha256::digest(garbage);
        let mut crafted = Vec::new();
        crafted.extend_from_slice(RULE_PACK_MAGIC);
        crafted.extend_from_slice(&RULE_PACK_FORMAT_MAJOR.to_le_bytes());
        crafted.extend_from_slice(&0u16.to_le_bytes());
        crafted.extend_from_slice(&(version.len() as u16).to_le_bytes());
        crafted.extend_from_slice(version);
        crafted.extend_from_slice(&digest);
        crafted.extend_from_slice(&(garbage.len() as u32).to_le_bytes());
        crafted.extend_from_slice(garbage);
        let decode_err = Alphabet::from_rule_pack(&crafted).unwrap_err();
        assert_eq!(decode_err.code(), "rule_pack");
        assert!(decode_err.to_string().contains("postcard"));
    }

    #[test]
    fn dir_compiler_matches_embedded_builtin_pack() {
        let data_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("data");
        let pack_bytes = compile_rule_pack_from_dir(&data_dir, "2026.12.1").unwrap();
        let compiled = Alphabet::from_rule_pack(&pack_bytes).unwrap();
        let builtin = Alphabet::builtin();
        assert_eq!(compiled.payload(), builtin.payload());
        assert_eq!(compiled.scripts(), builtin.scripts());
        assert_eq!(compiled.pairings(), builtin.pairings());
    }
}
