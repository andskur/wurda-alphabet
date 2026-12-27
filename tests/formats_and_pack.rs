//! Integration tests for file formats, JSON Schemas, rule pack binary codec, and loader.

use std::time::Instant;

use sha2::{Digest, Sha256};
use wurda_alphabet::{
    Alphabet, AlphabetError, BUILTIN_RULE_PACK, BasisKind, Boundary, Direction, FlatSegmentPattern,
    MAX_ANY_OF_LEN, MAX_RULE_PACK_PAYLOAD_BYTES, RULE_PACK_FORMAT_MAJOR, RULE_PACK_MAGIC,
    RuleAction, RuleCheck, RulePackPayload, RuleStatus, SegmentPattern, SegmentPatternSpec,
    SegmentReplacement, Separator, Span,
};

fn build_test_pack_bytes(content_version: &str, payload: &RulePackPayload) -> Vec<u8> {
    let payload_bytes = postcard::to_stdvec(payload).unwrap();
    let hash = Sha256::digest(&payload_bytes);
    let mut out = Vec::new();
    out.extend_from_slice(RULE_PACK_MAGIC);
    out.extend_from_slice(&RULE_PACK_FORMAT_MAJOR.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(content_version.len() as u16).to_le_bytes());
    out.extend_from_slice(content_version.as_bytes());
    out.extend_from_slice(&hash);
    out.extend_from_slice(&(payload_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&payload_bytes);
    out
}

#[test]
fn builtin_pack_loads_under_5ms_and_exposes_starter_metadata() {
    // Measure actual rule pack decoding across 5 runs without touching the shared OnceLock
    // cache, taking the best sample to avoid OS scheduler noise under parallel debug tests.
    let mut min_elapsed = std::time::Duration::MAX;
    let mut decoded = None;
    for _ in 0..5 {
        let start = Instant::now();
        let pack = Alphabet::from_rule_pack(BUILTIN_RULE_PACK).unwrap();
        let elapsed = start.elapsed();
        if elapsed < min_elapsed {
            min_elapsed = elapsed;
        }
        decoded = Some(pack);
    }
    let decoded = decoded.unwrap();
    // Keep the 5 ms decode gate strict in release builds; allow headroom for unoptimised
    // debug builds on shared CI runners now that the pack carries five scripts.
    let limit_ms = if cfg!(debug_assertions) { 25 } else { 5 };
    assert!(
        min_elapsed.as_millis() < limit_ms,
        "built-in rule pack decode min elapsed {min_elapsed:?}, expected under {limit_ms} ms"
    );

    let alpha = Alphabet::builtin();
    assert_eq!(&decoded, alpha);
    assert_eq!(alpha.rule_pack_version(), "2026.12.13");
    assert_eq!(alpha.format_version(), (RULE_PACK_FORMAT_MAJOR, 0));

    let scripts = alpha.scripts();
    assert_eq!(scripts.len(), 7);
    assert_eq!(scripts[0].id, "elder-futhark");
    assert_eq!(scripts[0].name, "Elder Futhark");
    assert_eq!(scripts[0].letters.len(), 24);
    assert_eq!(scripts[0].letters[0].id, "elder.fehu");
    assert_eq!(scripts[0].letters[3].id, "elder.ansuz");
    assert_eq!(scripts[0].letters[8].id, "elder.hagalaz");

    let pairings = alpha.pairings();
    assert_eq!(pairings.len(), 9);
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
            AlphabetError::UnsupportedDirection {
                direction: wurda_alphabet::Direction::Rtl,
                profile: "elder-futhark.early".into(),
            },
            "unsupported_direction",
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
fn invalid_rule_pack_headers_are_rejected_with_field_detail() {
    let empty_err = Alphabet::from_rule_pack(&[]).unwrap_err();
    assert_eq!(empty_err.code(), "rule_pack");
    assert!(empty_err.to_string().contains("magic"));

    let bad_magic = b"BADMAGIC\x01\x00\x00\x00";
    let magic_err = Alphabet::from_rule_pack(bad_magic).unwrap_err();
    assert_eq!(magic_err.code(), "rule_pack");
    assert!(magic_err.to_string().contains("magic"));

    let mut unsupported_major = Vec::new();
    unsupported_major.extend_from_slice(RULE_PACK_MAGIC);
    unsupported_major.extend_from_slice(&(RULE_PACK_FORMAT_MAJOR + 1).to_le_bytes());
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

    let bad_date_ver = build_test_pack_bytes("not-a-date", Alphabet::builtin().payload());
    let date_err = Alphabet::from_rule_pack(&bad_date_ver).unwrap_err();
    assert_eq!(date_err.code(), "rule_pack");
    assert!(date_err.to_string().contains("content_version"));

    // Oversized payload_len (> 1 MiB) is rejected before reading or decoding payload bytes.
    assert_eq!(MAX_RULE_PACK_PAYLOAD_BYTES, 1_048_576);
    let ver = b"2026.12.1";
    let mut oversized = Vec::new();
    oversized.extend_from_slice(RULE_PACK_MAGIC);
    oversized.extend_from_slice(&RULE_PACK_FORMAT_MAJOR.to_le_bytes());
    oversized.extend_from_slice(&0u16.to_le_bytes());
    oversized.extend_from_slice(&(ver.len() as u16).to_le_bytes());
    oversized.extend_from_slice(ver);
    oversized.extend_from_slice(&[0u8; 32]);
    oversized.extend_from_slice(&((MAX_RULE_PACK_PAYLOAD_BYTES as u32) + 1).to_le_bytes());
    let size_err = Alphabet::from_rule_pack(&oversized).unwrap_err();
    assert_eq!(size_err.code(), "rule_pack");
    assert!(size_err.to_string().contains("payload_len"));
}

#[test]
fn runtime_from_rule_pack_rejects_broken_payloads_with_valid_sha256() {
    let base = Alphabet::builtin().payload().clone();

    // 1. Duplicate source ID.
    let mut dup_source = base.clone();
    dup_source.sources.push(dup_source.sources[0].clone());
    let err =
        Alphabet::from_rule_pack(&build_test_pack_bytes("2026.12.1", &dup_source)).unwrap_err();
    assert!(err.to_string().contains("duplicate source id"), "{err}");

    // 2. Unknown sound on letter.
    let mut bad_sound = base.clone();
    bad_sound.scripts[0].letter[0].sounds = vec!["missing-sound".into()];
    let err =
        Alphabet::from_rule_pack(&build_test_pack_bytes("2026.12.1", &bad_sound)).unwrap_err();
    assert!(err.to_string().contains("letter[0].sounds[0]"), "{err}");

    // 3. Unknown letter in orthography rule.
    let mut bad_rule_letter = base.clone();
    bad_rule_letter.orthography[0].rule[0].action =
        RuleAction::Replace(SegmentReplacement::Letters(vec!["elder.missing".into()]));
    let err = Alphabet::from_rule_pack(&build_test_pack_bytes("2026.12.1", &bad_rule_letter))
        .unwrap_err();
    assert!(
        err.to_string().contains("action.replace.letters[0]"),
        "{err}"
    );

    // 4. Unknown source on rule.
    let mut bad_source = base.clone();
    bad_source.orthography[0].rule[0].sources = vec!["missing-source".into()];
    let err =
        Alphabet::from_rule_pack(&build_test_pack_bytes("2026.12.1", &bad_source)).unwrap_err();
    assert!(err.to_string().contains("rule[0].sources[0]"), "{err}");

    // 5. row_orders referencing an unknown letter.
    let mut bad_order = base.clone();
    bad_order.scripts[0]
        .row_orders
        .insert("kylver".into(), vec!["elder.missing".into()]);
    let err =
        Alphabet::from_rule_pack(&build_test_pack_bytes("2026.12.1", &bad_order)).unwrap_err();
    assert!(err.to_string().contains("row_orders.kylver[0]"), "{err}");

    // 6. Non-NFC string in phonology segment notation.
    let mut non_nfc = base.clone();
    non_nfc.phonology[0].segment[0].notation = "a\u{0304}".into();
    let err = Alphabet::from_rule_pack(&build_test_pack_bytes("2026.12.1", &non_nfc)).unwrap_err();
    assert!(err.to_string().contains("segment[0].notation"), "{err}");

    // 7. Invalid max_alternatives (> 16).
    let mut bad_alts = base.clone();
    bad_alts.pairings[0].defaults.max_alternatives = 17;
    let err = Alphabet::from_rule_pack(&build_test_pack_bytes("2026.12.1", &bad_alts)).unwrap_err();
    assert!(err.to_string().contains("max_alternatives"), "{err}");

    // 8. Invalid format_version (!= 1).
    let mut bad_fmt = base.clone();
    bad_fmt.scripts[0].format_version = 99;
    let err = Alphabet::from_rule_pack(&build_test_pack_bytes("2026.12.1", &bad_fmt)).unwrap_err();
    assert!(err.to_string().contains("format_version"), "{err}");

    // 9. same_as index out of range for match length.
    let mut bad_same_as = base.clone();
    if let SegmentPattern::Spec(spec) = &mut bad_same_as.orthography[0].rule[0].r#match[0] {
        spec.same_as = Some(2);
    }
    let err =
        Alphabet::from_rule_pack(&build_test_pack_bytes("2026.12.1", &bad_same_as)).unwrap_err();
    assert!(err.to_string().contains("same_as"), "{err}");

    // 10. Letter reference inside a phonology rule.
    let mut phon_letter = base.clone();
    let mut rule = base.orthography[0].rule[0].clone();
    rule.stage = wurda_alphabet::RuleStage::Phonology;
    rule.action = RuleAction::Replace(SegmentReplacement::Letters(vec!["elder.ansuz".into()]));
    phon_letter.phonology[0].rule.push(rule);
    let err =
        Alphabet::from_rule_pack(&build_test_pack_bytes("2026.12.1", &phon_letter)).unwrap_err();
    assert!(err.to_string().contains("action.replace.letters"), "{err}");

    // 11. Unknown sound in read expansion.
    let mut bad_read = base.clone();
    bad_read.orthography[0].rule[0]
        .read
        .push(wurda_alphabet::ReadExpansion {
            sounds: vec!["missing-sound".into()],
            note: None,
        });
    let err = Alphabet::from_rule_pack(&build_test_pack_bytes("2026.12.1", &bad_read)).unwrap_err();
    assert!(err.to_string().contains("read[0].sounds[0]"), "{err}");

    // 12. Transliteration separator not defined in script.
    let mut bad_sep = base.clone();
    bad_sep.transliteration[0]
        .separator
        .push(wurda_alphabet::TranslitSeparator {
            char: "·".into(),
            output: ".".into(),
            accepted: vec![],
        });
    let err = Alphabet::from_rule_pack(&build_test_pack_bytes("2026.12.1", &bad_sep)).unwrap_err();
    assert!(err.to_string().contains("separator[3].char"), "{err}");

    // 13. Status to_confirm requires check = pending.
    let mut bad_check = base.clone();
    bad_check.orthography[0].rule[0].status = RuleStatus::ToConfirm;
    bad_check.orthography[0].rule[0].check = RuleCheck::Confirmed;
    let err =
        Alphabet::from_rule_pack(&build_test_pack_bytes("2026.12.1", &bad_check)).unwrap_err();
    assert!(err.to_string().contains("rule[0].check"), "{err}");

    // 14. Oversized any_of list (> MAX_ANY_OF_LEN = 16).
    let mut bad_any_of = base.clone();
    bad_any_of.orthography[0].rule[0].r#match[0] =
        SegmentPattern::Spec(Box::new(SegmentPatternSpec {
            any_of: vec![FlatSegmentPattern::Boundary(Boundary::Word); MAX_ANY_OF_LEN + 1],
            ..Default::default()
        }));
    let err =
        Alphabet::from_rule_pack(&build_test_pack_bytes("2026.12.1", &bad_any_of)).unwrap_err();
    assert!(err.to_string().contains("any_of"), "{err}");

    // 15. Script variant citing unknown source.
    let mut bad_variant_src = base.clone();
    bad_variant_src.scripts[0].letter[8].variants[0].source = "missing-source".into();
    let err = Alphabet::from_rule_pack(&build_test_pack_bytes("2026.12.2", &bad_variant_src))
        .unwrap_err();
    assert!(err.to_string().contains("variants[0].source"), "{err}");

    // 16. Letter missing sources.
    let mut empty_letter_src = base.clone();
    empty_letter_src.scripts[0].letter[0].sources.clear();
    let err = Alphabet::from_rule_pack(&build_test_pack_bytes("2026.12.2", &empty_letter_src))
        .unwrap_err();
    assert!(err.to_string().contains("letter[0].sources"), "{err}");

    // 17. Merge action with fewer than 2 match patterns.
    let mut bad_merge = base.clone();
    bad_merge.orthography[0].rule[0].action = RuleAction::Merge(Default::default());
    let err =
        Alphabet::from_rule_pack(&build_test_pack_bytes("2026.12.5", &bad_merge)).unwrap_err();
    assert!(err.to_string().contains("action.merge"), "{err}");

    // 18. Set action matching a boundary segment is rejected at load time.
    let mut bad_set_pat = base.clone();
    bad_set_pat.orthography[0].rule[0].r#match = vec![SegmentPattern::Boundary(Boundary::Word)];
    bad_set_pat.orthography[0].rule[0].action = RuleAction::Set(Default::default());
    let err =
        Alphabet::from_rule_pack(&build_test_pack_bytes("2026.12.5", &bad_set_pat)).unwrap_err();
    assert!(err.to_string().contains("rule[0].match[0]"), "{err}");

    // 19. Merge action whose pattern can match a non-sound is rejected at load time.
    let mut bad_merge_pat = base.clone();
    bad_merge_pat.orthography[0].rule[0].r#match = vec![
        SegmentPattern::Spec(Box::new(SegmentPatternSpec {
            letter: vec!["elder.ansuz".into()],
            ..Default::default()
        })),
        SegmentPattern::Spec(Box::new(SegmentPatternSpec {
            same_as: Some(0),
            ..Default::default()
        })),
    ];
    bad_merge_pat.orthography[0].rule[0].action = RuleAction::Merge(Default::default());
    let err =
        Alphabet::from_rule_pack(&build_test_pack_bytes("2026.12.5", &bad_merge_pat)).unwrap_err();
    assert!(err.to_string().contains("rule[0].match[0]"), "{err}");

    // 20. Unknown sound ID in skip_if_word_has is rejected at load time.
    let mut bad_skip_sound = base;
    bad_skip_sound.orthography[0].rule[0].skip_if_word_has = vec!["no-such-sound".into()];
    let err =
        Alphabet::from_rule_pack(&build_test_pack_bytes("2026.12.5", &bad_skip_sound)).unwrap_err();
    assert!(
        err.to_string().contains("rule[0].skip_if_word_has[0]"),
        "{err}"
    );
}

#[test]
fn deep_nesting_crafted_pack_fails_cleanly_without_stack_overflow() {
    // Build a real RulePackPayload prefix and suffix around orthography[0].rule[0].match[0]
    // by locating the exact boundary byte difference between Word and Element patterns.
    let mut p_word = Alphabet::builtin().payload().clone();
    p_word.orthography[0].rule[0].r#match = vec![SegmentPattern::Boundary(Boundary::Word)];
    let mut p_elem = p_word.clone();
    p_elem.orthography[0].rule[0].r#match = vec![SegmentPattern::Boundary(Boundary::Element)];

    let bytes_word = postcard::to_stdvec(&p_word).unwrap();
    let bytes_elem = postcard::to_stdvec(&p_elem).unwrap();
    let diff_idx = bytes_word
        .iter()
        .zip(bytes_elem.iter())
        .position(|(a, b)| a != b)
        .expect("payloads must differ at match[0] boundary variant");
    assert_eq!(bytes_word[diff_idx - 1], 0x00); // SegmentPattern::Boundary tag

    let prefix = &bytes_word[..diff_idx - 1];
    let suffix = &bytes_word[diff_idx + 1..];

    // Construct 5,000 nested SegmentPattern::Spec { ..., any_of: [ ... ] } layers
    // in the old recursive postcard encoding:
    //   0x01 (SegmentPattern::Spec) + 13 zeros (12 empty Vecs + None same_as) + 0x01 (any_of len 1)
    let mut crafted_payload = Vec::with_capacity(prefix.len() + 5_000 * 15 + 2 + suffix.len());
    crafted_payload.extend_from_slice(prefix);
    let layer = [
        0x01u8, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01,
    ];
    for _ in 0..5_000 {
        crafted_payload.extend_from_slice(&layer);
    }
    crafted_payload.extend_from_slice(&[0x00, 0x00]); // Leaf Boundary::Word
    crafted_payload.extend_from_slice(suffix);

    let hash = Sha256::digest(&crafted_payload);
    let ver = b"2026.12.1";
    let mut pack = Vec::new();
    pack.extend_from_slice(RULE_PACK_MAGIC);
    pack.extend_from_slice(&RULE_PACK_FORMAT_MAJOR.to_le_bytes());
    pack.extend_from_slice(&0u16.to_le_bytes());
    pack.extend_from_slice(&(ver.len() as u16).to_le_bytes());
    pack.extend_from_slice(ver);
    pack.extend_from_slice(&hash);
    pack.extend_from_slice(&(crafted_payload.len() as u32).to_le_bytes());
    pack.extend_from_slice(&crafted_payload);

    let err = Alphabet::from_rule_pack(&pack).unwrap_err();
    assert_eq!(err.code(), "rule_pack");

    // Also ensure trailing unconsumed bytes inside a postcard payload are rejected.
    let mut padded_payload = postcard::to_stdvec(Alphabet::builtin().payload()).unwrap();
    padded_payload.resize(padded_payload.len() + 1024, 0x01);
    let padded_hash = Sha256::digest(&padded_payload);
    let mut padded_pack = Vec::new();
    padded_pack.extend_from_slice(RULE_PACK_MAGIC);
    padded_pack.extend_from_slice(&RULE_PACK_FORMAT_MAJOR.to_le_bytes());
    padded_pack.extend_from_slice(&0u16.to_le_bytes());
    padded_pack.extend_from_slice(&(ver.len() as u16).to_le_bytes());
    padded_pack.extend_from_slice(ver);
    padded_pack.extend_from_slice(&padded_hash);
    padded_pack.extend_from_slice(&(padded_payload.len() as u32).to_le_bytes());
    padded_pack.extend_from_slice(&padded_payload);

    let pad_err = Alphabet::from_rule_pack(&padded_pack).unwrap_err();
    assert_eq!(pad_err.code(), "rule_pack");
    assert!(pad_err.to_string().contains("unconsumed"), "{pad_err}");
}

#[cfg(feature = "authoring")]
mod authoring_tests {
    use std::path::PathBuf;

    use sha2::Digest;

    use wurda_alphabet::authoring::{
        AuthoringErrorKind, AuthoringInputs, FileKind, compile_rule_pack_from_dir,
        compile_rule_pack_from_inputs, parse_basis, parse_orthography, parse_pack, parse_pairings,
        parse_phonology, parse_script, parse_sounds, parse_sources, parse_translit,
        validate_toml_against_schema,
    };
    use wurda_alphabet::{
        Alphabet, RULE_PACK_FORMAT_MAJOR, RuleAction, RuleCheck, RuleStatus, SegmentPattern,
        SegmentReplacement, Separator,
    };

    const VALID_PACK: &str = include_str!("../data/pack.toml");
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
    fn all_starter_data_files_validate_and_parse() {
        assert_eq!(
            parse_pack("pack.toml", VALID_PACK).unwrap().content_version,
            "2026.12.13"
        );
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
                "pack invalid content_version",
                FileKind::Pack,
                r#"
format_version = 1
content_version = "2026.13.0"
"#,
                "content_version",
            ),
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
sources = ["wikipedia-elder-futhark"]
"#,
                "translit",
            ),
            (
                "script letter missing sources",
                FileKind::Script,
                r#"
format_version = 1
id = "elder-futhark"
name = "Elder Futhark"
[[letter]]
id = "elder.ansuz"
char = "ᚨ"
translit = "a"
sounds = ["a"]
names = [{ name = "*ansuz", language = "gem-pro", source = "wikipedia-elder-futhark" }]
"#,
                "sources",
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
sources = ["wikipedia-elder-futhark"]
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
check = "pending"
sources = ["rundata"]
"#,
                "mode",
            ),
            (
                "orthography missing check field",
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
mode = "default"
status = "attested"
sources = ["rundata"]
"#,
                "check",
            ),
            (
                "orthography nested any_of rejected",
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
match = [{ any_of = [{ any_of = [{ sound = "a" }] }] }]
action = "delete"
mode = "default"
status = "attested"
check = "pending"
sources = ["rundata"]
"#,
                "match",
            ),
            (
                "script variant missing source",
                FileKind::Script,
                r#"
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
variants = [{ id = "elder.hagalaz.double-bar", char = "ᚻ", description = "Continental inscriptions" }]
"#,
                "source",
            ),
            (
                "orthography any_of over 16 items rejected",
                FileKind::Orthography,
                r##"
format_version = 1
id = "elder-futhark.early"
version = "1.0.0"
script = "elder-futhark"
period = { from = 150, to = 500 }
[[rule]]
id = "eld.test"
stage = "cluster"
note = "Note"
match = [{ any_of = [
  "#", "+", "#", "+", "#", "+", "#", "+",
  "#", "+", "#", "+", "#", "+", "#", "+", "#"
] }]
action = "delete"
mode = "default"
status = "attested"
check = "pending"
sources = ["rundata"]
"##,
                "match",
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
    fn integrity_errors_report_original_file_and_unsorted_index() {
        // Put "z" before "a" and duplicate "z" at index 1 to ensure unsorted index 1
        // and file "sounds.toml" are reported rather than sorted index / "rule_pack".
        let unsorted_dup_sounds = r#"
format_version = 1
[[sound]]
id = "z"
ipa = "z"
class = "consonant"
place = "alveolar"
manner = "fricative"
voice = "yes"

[[sound]]
id = "z"
ipa = "z"
class = "consonant"
place = "alveolar"
manner = "fricative"
voice = "yes"

[[sound]]
id = "a"
ipa = "a"
class = "vowel"
height = "low"
backness = "central"
round = "no"
"#;
        let inputs = AuthoringInputs {
            sources: ("sources.toml", VALID_SOURCES),
            basis: ("basis.toml", VALID_BASIS),
            sounds: ("sounds.toml", unsorted_dup_sounds),
            pairings: ("pairings.toml", VALID_PAIRINGS),
            scripts: &[("scripts/elder-futhark.toml", VALID_SCRIPT)],
            phonology: &[("phonology/gem-pro.wiktionary.toml", VALID_PHONOLOGY)],
            orthography: &[("orthography/elder-futhark.early.toml", VALID_ORTHOGRAPHY)],
            transliteration: &[("translit/elder-futhark.standard.toml", VALID_TRANSLIT)],
        };
        let err = compile_rule_pack_from_inputs("2026.12.1", &inputs).unwrap_err();
        assert_eq!(err.kind, AuthoringErrorKind::Integrity);
        assert_eq!(err.file, "sounds.toml");
        assert_eq!(err.field, "sound[1].id");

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
        assert_eq!(err.file, "pairings.toml");
        assert!(err.field.contains("phonology"), "got {}", err.field);
    }

    #[test]
    fn rule_pack_round_trips_all_rule_actions_and_is_deterministic() {
        let rich_orthography = r##"
format_version = 1
id = "elder-futhark.early"
version = "1.0.0"
script = "elder-futhark"
period = { from = 150, to = 500, proposed = true }

[[rule]]
id = "eld.length"
stage = "feature"
note = "Long vowels shorten."
match = [{ class = "vowel", length = ["long", "overlong"] }]
action = { set = { length = "short" } }
mode = "always"
status = "attested"
status_note = "from about 400"
check = "pending"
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
check = "confirmed"
sources = ["rundata"]
read = [{ sounds = ["a"], note = "inverse" }]

[[rule]]
id = "eld.insert-before"
stage = "letter"
note = "Insert before test."
match = [{ letter = "elder.hagalaz" }]
action = { insert_before = { letters = ["elder.ansuz"] } }
mode = "variant"
status = "to_confirm"
check = "pending"
sources = ["rundata"]

[[rule]]
id = "eld.insert-after"
stage = "separator"
note = "Insert after test."
match = ["+"]
action = { insert_after = { separator = "single-dot" } }
mode = "always"
status = "attested"
check = "pending"
sources = ["rundata"]

[[rule]]
id = "eld.delete"
stage = "cluster"
note = "Delete test."
match = [{ sound = "x" }]
action = "delete"
mode = "default"
status = "attested"
check = "pending"
sources = ["rundata"]

[[rule]]
id = "eld.merge"
stage = "cluster"
note = "Merge test."
match = [{ class = "consonant", length = "short" }, { same_as = 0 }]
action = { merge = { length = "long" } }
mode = "always"
status = "convention"
check = "pending"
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
        assert_eq!(rules.len(), 6);
        assert!(matches!(rules[5].action, RuleAction::Merge(_)));
        assert!(matches!(rules[0].action, RuleAction::Set(_)));
        assert_eq!(rules[0].status_note.as_deref(), Some("from about 400"));
        assert_eq!(rules[0].check, RuleCheck::Pending);
        assert!(matches!(
            rules[1].action,
            RuleAction::Replace(SegmentReplacement::Letters(_))
        ));
        assert!(matches!(rules[1].left[0], SegmentPattern::Boundary(_)));
        assert_eq!(rules[1].check, RuleCheck::Confirmed);
        assert_eq!(rules[2].status, RuleStatus::ToConfirm);
        assert!(matches!(rules[2].action, RuleAction::InsertBefore(_)));
        assert!(matches!(
            rules[3].action,
            RuleAction::InsertAfter(SegmentReplacement::Separator(Separator::SingleDot))
        ));
        assert!(matches!(rules[4].action, RuleAction::Delete));

        // Verify unsupported newer minor version and legacy major version fail clearly.
        let mut newer_minor = pack_a.clone();
        newer_minor[10..12].copy_from_slice(&5u16.to_le_bytes());
        let minor_err = Alphabet::from_rule_pack(&newer_minor).unwrap_err();
        assert_eq!(minor_err.code(), "rule_pack");
        assert!(
            minor_err.to_string().contains("format_minor"),
            "{minor_err}"
        );

        let mut old_major = pack_a.clone();
        old_major[8..10].copy_from_slice(&1u16.to_le_bytes());
        old_major[10..12].copy_from_slice(&0u16.to_le_bytes());
        let major_err = Alphabet::from_rule_pack(&old_major).unwrap_err();
        assert_eq!(major_err.code(), "rule_pack");
        assert!(
            major_err.to_string().contains("format_major"),
            "{major_err}"
        );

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
        let digest = sha2::Sha256::digest(garbage);
        let mut crafted = Vec::new();
        crafted.extend_from_slice(wurda_alphabet::RULE_PACK_MAGIC);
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
        let pack_bytes = compile_rule_pack_from_dir(&data_dir, "2026.12.3").unwrap();
        let compiled = Alphabet::from_rule_pack(&pack_bytes).unwrap();
        let builtin = Alphabet::builtin();
        assert_eq!(compiled.payload(), builtin.payload());
        assert_eq!(compiled.scripts(), builtin.scripts());
        assert_eq!(compiled.pairings(), builtin.pairings());
    }
}

#[test]
fn runtime_from_rule_pack_rejects_invalid_key_family_constraints() {
    let base = Alphabet::builtin().payload().clone();
    // The three Younger Futhark profiles share one key family; the others have none.
    let family: Vec<usize> = (0..base.orthography.len())
        .filter(|&i| base.orthography[i].key_family.as_deref() == Some("younger-futhark"))
        .collect();
    let elder = base
        .orthography
        .iter()
        .position(|o| o.id == "elder-futhark.early")
        .expect("elder futhark profile");
    assert_eq!(family.len(), 3);

    // 1. Invalid key_family pattern (uppercase / space).
    let mut bad_pattern = base.clone();
    bad_pattern.orthography[family[0]].key_family = Some("Younger Futhark".to_owned());
    let bytes = build_test_pack_bytes("2026.12.8", &bad_pattern);
    let err = Alphabet::from_rule_pack(&bytes).unwrap_err();
    assert_eq!(err.code(), "rule_pack");
    assert!(err.to_string().contains("key_family"), "got: {err}");

    // 2. Empty key_family.
    let mut empty_fam = base.clone();
    empty_fam.orthography[family[0]].key_family = Some(String::new());
    let bytes = build_test_pack_bytes("2026.12.8", &empty_fam);
    let err = Alphabet::from_rule_pack(&bytes).unwrap_err();
    assert_eq!(err.code(), "rule_pack");
    assert!(err.to_string().contains("key_family"), "got: {err}");

    // 3. Mismatched major version within the same key_family.
    let mut bad_major = base.clone();
    bad_major.orthography[family[1]].version = "2.0.0".to_owned();
    let bytes = build_test_pack_bytes("2026.12.8", &bad_major);
    let err = Alphabet::from_rule_pack(&bytes).unwrap_err();
    assert_eq!(err.code(), "rule_pack");
    assert!(
        err.to_string().contains("share the same major version"),
        "got: {err}"
    );

    // 4. key_family collides with an unrelated orthography profile's id.
    let mut collision = base;
    let elder_id = collision.orthography[elder].id.clone();
    collision.orthography[family[0]].key_family = Some(elder_id);
    collision.orthography[family[1]].key_family = None;
    collision.orthography[family[2]].key_family = None;
    let bytes = build_test_pack_bytes("2026.12.8", &collision);
    let err = Alphabet::from_rule_pack(&bytes).unwrap_err();
    assert_eq!(err.code(), "rule_pack");
    assert!(err.to_string().contains("collides"), "got: {err}");
}
