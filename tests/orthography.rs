//! Integration tests for the Proto-Germanic to Elder Futhark spelling profile and writer.

use std::collections::BTreeSet;

use proptest::prelude::*;
use unicode_normalization::UnicodeNormalization;
use wurda_alphabet::{
    Alphabet, AlphabetError, Alternative, BasisKind, Direction, ProfileRef, RuleCheck, RuleMode,
    RuleStatus, RuleToggle, Separator, Span, Stage, WarningKind, WriteRequest,
};

fn write_default(text: &str) -> wurda_alphabet::Rendering {
    Alphabet::builtin()
        .write(&WriteRequest {
            text,
            pairing: "gem-pro.elder-futhark",
            separator: None,
            direction: None,
            max_alternatives: 4,
            trace: true,
        })
        .unwrap_or_else(|e| panic!("write failed for {text:?}: {e}"))
}

#[test]
fn elder_futhark_early_profile_preserves_spec_statuses_and_pending_checks() {
    let alpha = Alphabet::builtin();
    let ortho = alpha
        .orthography_profiles()
        .iter()
        .find(|p| p.id == "elder-futhark.early")
        .expect("elder-futhark.early profile");

    assert_eq!(ortho.version, "1.0.0");
    assert_eq!(ortho.script, "elder-futhark");
    assert_eq!(ortho.period.from, 150);
    assert_eq!(ortho.period.to, 500);
    assert!(ortho.period.proposed);

    for rule in &ortho.rule {
        assert_eq!(
            rule.check,
            RuleCheck::Pending,
            "rule '{}' must remain check = pending prior to expert review",
            rule.id
        );
        assert!(
            !rule.sources.is_empty(),
            "rule '{}' must cite at least one source",
            rule.id
        );
        assert!(!rule.note.is_empty(), "rule '{}' needs a note", rule.id);
    }

    let dir_meta = ortho
        .direction
        .as_ref()
        .expect("direction metadata for eld.direction");
    assert_eq!(dir_meta.id, "eld.direction");
    assert_eq!(dir_meta.default, Direction::Ltr);
    assert_eq!(
        dir_meta.supported,
        vec![Direction::Ltr, Direction::Rtl, Direction::Boustrophedon]
    );
    assert_eq!(dir_meta.mode, RuleMode::Default);
    assert_eq!(dir_meta.status, RuleStatus::Attested);
    assert!(
        dir_meta
            .status_note
            .as_deref()
            .is_some_and(|n| n.contains("both directions and boustrophedon occur"))
    );
    assert!(!dir_meta.sources.is_empty());
    assert_eq!(dir_meta.check, RuleCheck::Pending);

    let find_rule = |id: &str| {
        ortho
            .rule
            .iter()
            .find(|r| r.id == id)
            .unwrap_or_else(|| panic!("missing rule '{id}'"))
    };

    assert_eq!(find_rule("eld.ng").mode, RuleMode::Default);
    assert_eq!(find_rule("eld.ng").status, RuleStatus::Attested);
    assert_eq!(
        find_rule("eld.ng").status_note.as_deref(),
        Some("attested from about 400")
    );
    assert_eq!(find_rule("eld.ng-split").mode, RuleMode::Variant);
    assert_eq!(
        find_rule("eld.ng-split").replaces.as_deref(),
        Some("eld.ng")
    );
    assert_eq!(find_rule("eld.ng-split").status, RuleStatus::ToConfirm);
    assert!(
        find_rule("eld.ng-split")
            .status_note
            .as_deref()
            .is_some_and(|n| {
                n.contains("ᛜ is not attested before about 400") && n.contains("source to find")
            })
    );

    assert_eq!(find_rule("eld.nasal-stop").mode, RuleMode::Default);
    assert_eq!(find_rule("eld.nasal-stop").status, RuleStatus::Attested);
    assert_eq!(find_rule("eld.nasal-stop-written").mode, RuleMode::Variant);
    assert_eq!(
        find_rule("eld.nasal-stop-written").replaces.as_deref(),
        Some("eld.nasal-stop")
    );
    assert_eq!(
        find_rule("eld.nasal-stop-written").status,
        RuleStatus::ToConfirm
    );
    assert!(
        find_rule("eld.nasal-stop-written")
            .status_note
            .as_deref()
            .is_some_and(|n| n.contains("inscriptions to choose"))
    );

    for labiovelar in [
        "eld.labiovelar.kw",
        "eld.labiovelar.gw",
        "eld.labiovelar.hw",
    ] {
        assert_eq!(find_rule(labiovelar).status, RuleStatus::Convention);
        assert!(
            find_rule(labiovelar)
                .status_note
                .as_deref()
                .is_some_and(|n| {
                    n.contains("no single rune exists") && n.contains("inscriptions to confirm")
                })
        );
    }

    assert!(
        find_rule("eld.e1")
            .status_note
            .as_deref()
            .is_some_and(|n| n.contains("Proto-Germanic form written as reconstructed; to confirm"))
    );

    assert_eq!(find_rule("eld.e2").mode, RuleMode::Default);
    assert_eq!(find_rule("eld.e2").status, RuleStatus::Convention);
    assert!(
        find_rule("eld.e2")
            .status_note
            .as_deref()
            .is_some_and(|n| n.contains("value of ᛇ disputed"))
    );
    assert_eq!(find_rule("eld.e2-eihwaz").mode, RuleMode::Variant);
    assert_eq!(
        find_rule("eld.e2-eihwaz").replaces.as_deref(),
        Some("eld.e2")
    );
    assert_eq!(find_rule("eld.e2-eihwaz").status, RuleStatus::Convention);
    assert!(
        find_rule("eld.e2-eihwaz")
            .status_note
            .as_deref()
            .is_some_and(|n| n.contains("placeholder"))
    );
}

#[test]
fn hildiz_returns_runes_glyphs_trace_basis_and_profile_versions() {
    let alpha = Alphabet::builtin();
    let res = write_default("*hildiz");
    assert_eq!(res.text, "ᚺᛁᛚᛞᛁᛉ");
    assert_eq!(res.transliteration, "hildiz");
    assert_eq!(res.direction, Direction::Ltr);
    assert!(res.alternatives.is_empty());
    assert!(res.warnings.is_empty());

    assert_eq!(res.rule_pack_version, alpha.rule_pack_version());
    assert_eq!(res.rule_pack_version, "2026.12.13");
    assert_eq!(res.pairing.id, "gem-pro.elder-futhark");
    assert_eq!(
        res.pairing.phonology,
        ProfileRef {
            id: "gem-pro.wiktionary".to_owned(),
            version: "1.0.0".to_owned(),
        }
    );
    assert_eq!(
        res.pairing.orthography,
        ProfileRef {
            id: "elder-futhark.early".to_owned(),
            version: "1.0.0".to_owned(),
        }
    );
    assert_eq!(
        res.pairing.transliteration,
        ProfileRef {
            id: "elder-futhark.standard".to_owned(),
            version: "1.0.0".to_owned(),
        }
    );

    assert_eq!(res.basis.kind, BasisKind::Convention);
    assert_eq!(res.basis.text_id, "basis.gem-pro.elder-futhark");
    assert_eq!(
        res.basis.text,
        "Proto-Germanic is reconstructed and was never written in runes. The oldest runic inscriptions are in early Northwest Germanic. This rendering writes the Proto-Germanic sounds with the sound values of the Elder Futhark and the spelling habits of inscriptions from the 2nd to the 5th century. It does not apply the sound changes that separate those inscriptions from Proto-Germanic, so a word can look different on a real object: Proto-Germanic *hurną, horna on the Gallehus horn."
    );

    let glyph_summary: Vec<(&str, Option<char>, Span)> = res
        .glyphs
        .iter()
        .map(|g| (g.letter.as_str(), g.char, g.input_span))
        .collect();
    assert_eq!(
        glyph_summary,
        vec![
            ("elder.hagalaz", Some('ᚺ'), Span::new(1, 2)),
            ("elder.isaz", Some('ᛁ'), Span::new(2, 3)),
            ("elder.laguz", Some('ᛚ'), Span::new(3, 4)),
            ("elder.dagaz", Some('ᛞ'), Span::new(4, 5)),
            ("elder.isaz", Some('ᛁ'), Span::new(5, 6)),
            ("elder.algiz", Some('ᛉ'), Span::new(6, 7)),
        ]
    );

    assert!(res.trace.iter().any(|s| s.stage == Stage::Normalise));
    assert!(res.trace.iter().any(|s| {
        s.stage == Stage::Segment
            && s.rule == "segment"
            && s.after == "x i l d i z"
            && s.span == Span::new(1, 7)
    }));
    assert!(
        res.trace
            .iter()
            .any(|s| s.stage == Stage::Letter && s.rule == "eld.z" && s.span == Span::new(6, 7))
    );
    assert!(
        res.trace
            .iter()
            .any(|s| s.stage == Stage::Letter && s.rule == "eld.letters")
    );

    // trace = false omits trace steps while producing the exact same rendering.
    let quiet = Alphabet::builtin()
        .write(&WriteRequest::new("*hildiz", "gem-pro.elder-futhark"))
        .unwrap();
    assert!(quiet.trace.is_empty());
    assert_eq!(quiet.text, res.text);
    assert_eq!(quiet.glyphs, res.glyphs);
}

#[test]
fn every_spec_spelling_rule_and_example_renders_correctly() {
    // 1. eld.length
    let tawido = write_default("*tawidō");
    assert_eq!(tawido.text, "ᛏᚨᚹᛁᛞᛟ");
    assert_eq!(tawido.transliteration, "tawido");
    assert!(tawido.trace.iter().any(|s| s.rule == "eld.length"));
    assert_eq!(write_default("*tawidô").text, "ᛏᚨᚹᛁᛞᛟ");

    // 2. eld.nasal-vowel
    let swerda = write_default("*swerdą");
    assert_eq!(swerda.text, "ᛊᚹᛖᚱᛞᚨ");
    assert_eq!(swerda.transliteration, "swerda");
    assert!(swerda.trace.iter().any(|s| s.rule == "eld.nasal-vowel"));
    assert!(swerda.alternatives.is_empty());

    // 3. eld.geminate
    let mannaz = write_default("*mannaz");
    assert_eq!(mannaz.text, "ᛗᚨᚾᚨᛉ");
    assert_eq!(mannaz.transliteration, "manaz");
    assert!(mannaz.trace.iter().any(|s| s.rule == "eld.geminate"));
    assert_eq!(mannaz.glyphs[2].input_span, Span::new(3, 5));

    // 4-5. eld.ng (default) & eld.ng-split (variant) + eld.labiovelar.gw
    let ingwaz = write_default("*ingwaz");
    assert_eq!(ingwaz.text, "ᛁᛜᚹᚨᛉ");
    assert_eq!(ingwaz.transliteration, "iŋwaz");
    assert!(ingwaz.trace.iter().any(|s| s.rule == "eld.labiovelar.gw"));
    assert!(ingwaz.trace.iter().any(|s| s.rule == "eld.ng"));
    assert_eq!(
        ingwaz.alternatives,
        vec![Alternative {
            text: "ᛁᚾᚷᚹᚨᛉ".to_owned(),
            transliteration: "ingwaz".to_owned(),
            toggled: vec![RuleToggle {
                rule: "eld.ng-split".to_owned(),
                active: true,
            }],
        }]
    );

    let singwana = write_default("*singwaną");
    assert_eq!(singwana.text, "ᛊᛁᛜᚹᚨᚾᚨ");
    assert_eq!(singwana.transliteration, "siŋwana");
    assert_eq!(
        singwana.alternatives,
        vec![Alternative {
            text: "ᛊᛁᚾᚷᚹᚨᚾᚨ".to_owned(),
            transliteration: "singwana".to_owned(),
            toggled: vec![RuleToggle {
                rule: "eld.ng-split".to_owned(),
                active: true,
            }],
        }]
    );

    let bankiz = write_default("*bankiz");
    assert_eq!(bankiz.text, "ᛒᚨᛜᚲᛁᛉ");
    assert_eq!(
        bankiz.alternatives,
        vec![Alternative {
            text: "ᛒᚨᚾᚲᛁᛉ".to_owned(),
            transliteration: "bankiz".to_owned(),
            toggled: vec![RuleToggle {
                rule: "eld.ng-split".to_owned(),
                active: true,
            }],
        }]
    );

    // 6-7. eld.nasal-stop (default: nasal omitted) & eld.nasal-stop-written (variant)
    let hundaz = write_default("hundaz");
    assert_eq!(hundaz.text, "ᚺᚢᛞᚨᛉ");
    assert_eq!(hundaz.transliteration, "hudaz");
    assert_eq!(hundaz.trace[0].stage, Stage::Segment);
    assert_eq!(hundaz.trace[0].rule, "segment");
    assert_eq!(hundaz.trace[0].after, "x u n d a z");
    assert_eq!(hundaz.trace[0].note, "sounds from hundaz");
    assert_eq!(hundaz.trace[0].span, Span::new(0, 6));
    assert!(
        hundaz
            .trace
            .iter()
            .any(|s| s.rule == "eld.nasal-stop" && s.after.is_empty() && s.span == Span::new(2, 3))
    );
    assert_eq!(
        hundaz.alternatives,
        vec![Alternative {
            text: "ᚺᚢᚾᛞᚨᛉ".to_owned(),
            transliteration: "hundaz".to_owned(),
            toggled: vec![RuleToggle {
                rule: "eld.nasal-stop-written".to_owned(),
                active: true,
            }],
        }]
    );

    // Vimose comb: harja -> ᚺᚨᚱᛃᚨ
    let harja = write_default("harja");
    assert_eq!(harja.text, "ᚺᚨᚱᛃᚨ");
    assert_eq!(harja.transliteration, "harja");
    assert!(harja.alternatives.is_empty());

    // 8. eld.labiovelar (.hw, .kw, .gw)
    let hwat = write_default("*hwat");
    assert_eq!(hwat.text, "ᚺᚹᚨᛏ");
    assert!(hwat.trace.iter().any(|s| s.rule == "eld.labiovelar.hw"));
    assert_eq!(hwat.glyphs[0].input_span, Span::new(1, 3));
    assert_eq!(hwat.glyphs[1].input_span, Span::new(1, 3));

    let kwemana = write_default("*kwemaną");
    assert_eq!(kwemana.text, "ᚲᚹᛖᛗᚨᚾᚨ");
    assert!(kwemana.trace.iter().any(|s| s.rule == "eld.labiovelar.kw"));

    // 9. eld.diphthong
    let hlaibaz = write_default("*hlaibaz");
    assert_eq!(hlaibaz.text, "ᚺᛚᚨᛁᛒᚨᛉ");
    assert!(hlaibaz.trace.iter().any(|s| s.rule == "eld.diphthong"));
    assert_eq!(write_default("*augô").text, "ᚨᚢᚷᛟ");
    assert_eq!(write_default("*leubaz").text, "ᛚᛖᚢᛒᚨᛉ");
    assert_eq!(write_default("*niujaz").text, "ᚾᛁᚢᛃᚨᛉ");

    // 10. eld.e1
    let mekijaz = write_default("*mēkijaz");
    assert_eq!(mekijaz.text, "ᛗᛖᚲᛁᛃᚨᛉ");
    assert!(mekijaz.trace.iter().any(|s| s.rule == "eld.e1"));

    // 11-12. eld.e2 (default) & eld.e2-eihwaz (variant)
    let her = write_default("*hē₂r");
    assert_eq!(her.text, "ᚺᛖᚱ");
    assert_eq!(her.transliteration, "her");
    assert!(her.trace.iter().any(|s| s.rule == "eld.e2"));
    assert_eq!(her.alternatives[0].text, "ᚺᛇᚱ");
    assert_eq!(her.alternatives[0].transliteration, "hïr");
    assert_eq!(
        her.alternatives[0].toggled,
        vec![RuleToggle {
            rule: "eld.e2-eihwaz".to_owned(),
            active: true,
        }]
    );

    // 14. eld.letters (*þurisaz)
    let thurisaz = write_default("*þurisaz");
    assert_eq!(thurisaz.text, "ᚦᚢᚱᛁᛊᚨᛉ");
    assert_eq!(thurisaz.transliteration, "þurisaz");
    assert!(thurisaz.warnings.is_empty());

    // 15. eld.separator (default none vs space, single-dot, double-dot, cross)
    let phrase_default = write_default("ek hlewagastiz");
    assert_eq!(phrase_default.text, "ᛖᚲᚺᛚᛖᚹᚨᚷᚨᛊᛏᛁᛉ");
    assert_eq!(phrase_default.transliteration, "ekhlewagastiz");
    assert!(
        phrase_default
            .trace
            .iter()
            .any(|s| s.stage == Stage::Separator && s.rule == "eld.separator")
    );

    for (sep, expected_text, expected_tr) in [
        (Separator::Space, "ᛖᚲ ᚺᛚᛖᚹᚨᚷᚨᛊᛏᛁᛉ", "ek hlewagastiz"),
        (Separator::SingleDot, "ᛖᚲ᛫ᚺᛚᛖᚹᚨᚷᚨᛊᛏᛁᛉ", "ek·hlewagastiz"),
        (Separator::DoubleDot, "ᛖᚲ᛬ᚺᛚᛖᚹᚨᚷᚨᛊᛏᛁᛉ", "ek:hlewagastiz"),
        (Separator::Cross, "ᛖᚲ᛭ᚺᛚᛖᚹᚨᚷᚨᛊᛏᛁᛉ", "ek+hlewagastiz"),
    ] {
        let rendered = Alphabet::builtin()
            .write(&WriteRequest {
                text: "ek hlewagastiz",
                pairing: "gem-pro.elder-futhark",
                separator: Some(sep),
                direction: None,
                max_alternatives: 0,
                trace: true,
            })
            .unwrap();
        assert_eq!(rendered.text, expected_text);
        assert_eq!(rendered.transliteration, expected_tr);
    }

    // 16. eld.direction (logical text order preserved; hint matches request)
    for dir in [Direction::Ltr, Direction::Rtl, Direction::Boustrophedon] {
        let rendered = Alphabet::builtin()
            .write(&WriteRequest {
                text: "*hildiz",
                pairing: "gem-pro.elder-futhark",
                separator: None,
                direction: Some(dir),
                max_alternatives: 0,
                trace: false,
            })
            .unwrap();
        assert_eq!(rendered.text, "ᚺᛁᛚᛞᛁᛉ");
        assert_eq!(rendered.direction, dir);
    }
}

#[test]
fn warnings_alternatives_limits_and_nfd_caller_spans() {
    let alpha = Alphabet::builtin();

    // UnattestedInPeriod warning on letters first attested ~400 (pertho, ingwaz)
    let pertho = write_default("*perþō");
    assert_eq!(pertho.text, "ᛈᛖᚱᚦᛟ");
    assert!(pertho.warnings.iter().any(|w| {
        w.kind == WarningKind::UnattestedInPeriod && w.subject.as_deref() == Some("elder.pertho")
    }));

    // InputSubstitution warning (`th -> þ`) preserves exact caller byte span
    let typed_th = write_default("*thurisaz");
    assert_eq!(typed_th.text, "ᚦᚢᚱᛁᛊᚨᛉ");
    assert_eq!(typed_th.glyphs[0].input_span, Span::new(1, 3));
    assert!(
        typed_th.warnings.iter().any(|w| {
            w.kind == WarningKind::InputSubstitution && w.span == Some(Span::new(1, 3))
        })
    );

    // NFD caller spans survive phonology -> orthography -> glyphs
    // "*" (0..1) + "h" (1..2) + "a\u{0304}" (2..5) + "g" (5..6) + "a" (6..7) + "l" (7..8) + "a\u{0328}" (8..11) + "z" (11..12)
    let nfd = write_default("*ha\u{0304}gala\u{0328}z");
    assert_eq!(nfd.text, "ᚺᚨᚷᚨᛚᚨᛉ");
    assert_eq!(nfd.glyphs[0].input_span, Span::new(1, 2));
    assert_eq!(nfd.glyphs[1].input_span, Span::new(2, 5));
    assert_eq!(nfd.glyphs[5].input_span, Span::new(8, 11));
    assert_eq!(nfd.glyphs[6].input_span, Span::new(11, 12));

    // Hyphen compound boundary (`normalise.-`) must NOT raise an InputSubstitution warning.
    let compound = write_default("*hlewa-gastiz");
    assert_eq!(compound.text, "ᚺᛚᛖᚹᚨᚷᚨᛊᛏᛁᛉ");
    assert!(
        compound
            .warnings
            .iter()
            .all(|w| w.kind != WarningKind::InputSubstitution)
    );

    // Alternatives limit default 4, cap 16, error on 17; single toggles before pairs, deduplicated,
    // and never emit disallowed `ᛜᚷ`.
    let multi = "*ingwaz *hundaz *hē₂r";
    let alts_4 = alpha
        .write(&WriteRequest {
            text: multi,
            pairing: "gem-pro.elder-futhark",
            separator: None,
            direction: None,
            max_alternatives: 4,
            trace: false,
        })
        .unwrap();
    assert_eq!(alts_4.alternatives.len(), 4);
    assert!(
        alts_4.alternatives[..3]
            .iter()
            .all(|a| a.toggled.len() == 1)
    );
    assert_eq!(alts_4.alternatives[3].toggled.len(), 2);

    let alts_16 = alpha
        .write(&WriteRequest {
            text: multi,
            pairing: "gem-pro.elder-futhark",
            separator: None,
            direction: None,
            max_alternatives: 16,
            trace: false,
        })
        .unwrap();
    assert_eq!(alts_16.alternatives.len(), 6);
    assert!(alts_16.alternatives.iter().any(|a| a.toggled.len() == 2));
    assert!(alts_16.alternatives.iter().all(|a| !a.text.contains("ᛜᚷ")));
    let unique_texts: BTreeSet<&str> = alts_16
        .alternatives
        .iter()
        .map(|a| a.text.as_str())
        .collect();
    assert_eq!(unique_texts.len(), alts_16.alternatives.len());
    assert!(!unique_texts.contains(alts_16.text.as_str()));

    let err_17 = alpha
        .write(&WriteRequest {
            text: "*hildiz",
            pairing: "gem-pro.elder-futhark",
            separator: None,
            direction: None,
            max_alternatives: 17,
            trace: false,
        })
        .unwrap_err();
    assert_eq!(
        err_17,
        AlphabetError::InputTooLong {
            field: "max_alternatives".to_owned(),
            limit: 16,
        }
    );

    // Unknown pairing and empty input errors.
    assert_eq!(
        alpha
            .write(&WriteRequest::new("*hildiz", "missing.pairing"))
            .unwrap_err(),
        AlphabetError::UnknownPairing {
            id: "missing.pairing".to_owned(),
        }
    );
    assert_eq!(
        alpha
            .write(&WriteRequest::new("   ", "gem-pro.elder-futhark"))
            .unwrap_err(),
        AlphabetError::EmptyInput
    );
}

#[cfg(feature = "authoring")]
#[test]
fn elder_futhark_early_toml_validates_against_schema_and_rejects_broken_replaces_and_direction() {
    use wurda_alphabet::authoring::{
        AuthoringErrorKind, AuthoringInputs, FileKind, compile_rule_pack_from_inputs,
        parse_orthography, validate_toml_against_schema,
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

    validate_toml_against_schema(
        FileKind::Orthography,
        "orthography/elder-futhark.early.toml",
        VALID_ORTHOGRAPHY,
    )
    .unwrap();
    let parsed =
        parse_orthography("orthography/elder-futhark.early.toml", VALID_ORTHOGRAPHY).unwrap();
    assert_eq!(parsed.id, "elder-futhark.early");
    assert!(parsed.direction.is_some());
    assert_eq!(parsed.rule.len(), 17);

    let compile_with = |ortho: &str, pairings: &str| {
        let inputs = AuthoringInputs {
            sources: ("sources.toml", VALID_SOURCES),
            basis: ("basis.toml", VALID_BASIS),
            sounds: ("sounds.toml", VALID_SOUNDS),
            scripts: &[("scripts/elder-futhark.toml", VALID_SCRIPT)],
            phonology: &[("phonology/gem-pro.wiktionary.toml", VALID_PHONOLOGY)],
            orthography: &[("orthography/elder-futhark.early.toml", ortho)],
            transliteration: &[("translit/elder-futhark.standard.toml", VALID_TRANSLIT)],
            pairings: ("pairings.toml", pairings),
        };
        compile_rule_pack_from_inputs("2026.12.6", &inputs)
    };

    // 1. Invalid `replaces`: unknown target, non-default target, wrong stage, non-variant rule.
    for (needle, replacement, expected_msg) in [
        (
            "replaces = \"eld.ng\"",
            "replaces = \"eld.missing\"",
            "unknown replaced rule",
        ),
        (
            "replaces = \"eld.ng\"",
            "replaces = \"eld.geminate\"",
            "must have mode = 'default'",
        ),
        (
            "replaces = \"eld.ng\"",
            "replaces = \"eld.separator\"",
            "is in stage",
        ),
        (
            "mode = \"variant\"\nreplaces = \"eld.ng\"",
            "mode = \"always\"\nreplaces = \"eld.ng\"",
            "only 'variant' rules may declare replaces",
        ),
    ] {
        let broken = VALID_ORTHOGRAPHY.replacen(needle, replacement, 1);
        let err = compile_with(&broken, VALID_PAIRINGS).unwrap_err();
        assert_eq!(err.kind, AuthoringErrorKind::Integrity);
        assert!(err.field.contains("replaces"), "unexpected err: {err}");
        assert!(err.message.contains(expected_msg), "unexpected err: {err}");
    }

    // 2. Tightened `direction_rule` schema rejects non-default mode, `to_confirm`, empty sources.
    for (needle, replacement) in [
        (
            "mode = \"default\"\nstatus = \"attested\"",
            "mode = \"variant\"\nstatus = \"attested\"",
        ),
        (
            "status = \"attested\"\nstatus_note = \"both",
            "status = \"to_confirm\"\nstatus_note = \"both",
        ),
        (
            "sources = [\"wikipedia-elder-futhark\"]\n\n# 1.",
            "sources = []\n\n# 1.",
        ),
    ] {
        let broken = VALID_ORTHOGRAPHY.replacen(needle, replacement, 1);
        let err = compile_with(&broken, VALID_PAIRINGS).unwrap_err();
        assert_eq!(err.kind, AuthoringErrorKind::SchemaValidation);
    }

    // 3. Pairing `defaults.direction` cannot drift from orthography `direction.default`.
    let drifted_pairings = VALID_PAIRINGS.replacen("direction = \"ltr\"", "direction = \"rtl\"", 1);
    let drift_err = compile_with(VALID_ORTHOGRAPHY, &drifted_pairings).unwrap_err();
    assert_eq!(drift_err.kind, AuthoringErrorKind::Integrity);
    assert!(drift_err.field.contains("defaults.direction"));

    // 4. Writer checks `WriteRequest.direction` against `ortho.direction.supported` and falls back
    //    to `ortho.direction.default`.
    let restricted_ortho = VALID_ORTHOGRAPHY.replacen(
        "supported = [\"ltr\", \"rtl\", \"boustrophedon\"]",
        "supported = [\"ltr\"]",
        1,
    );
    let pack = compile_with(&restricted_ortho, VALID_PAIRINGS).unwrap();
    let restricted_alpha = Alphabet::from_rule_pack(&pack).unwrap();
    let default_render = restricted_alpha
        .write(&WriteRequest::new("*hildiz", "gem-pro.elder-futhark"))
        .unwrap();
    assert_eq!(default_render.direction, Direction::Ltr);

    let bad_dir_err = restricted_alpha
        .write(&WriteRequest {
            text: "*hildiz",
            pairing: "gem-pro.elder-futhark",
            separator: None,
            direction: Some(Direction::Rtl),
            max_alternatives: 4,
            trace: false,
        })
        .unwrap_err();
    assert_eq!(
        bad_dir_err,
        AlphabetError::UnsupportedDirection {
            direction: Direction::Rtl,
            profile: "elder-futhark.early".to_owned(),
        }
    );
    assert_eq!(bad_dir_err.code(), "unsupported_direction");
}

proptest! {
    #[test]
    fn write_is_deterministic_with_bounded_sorted_glyph_spans_and_distinct_alternatives(
        units in prop::collection::vec(
            prop_oneof![
                Just("a"), Just("ā"), Just("ą"),
                Just("e"), Just("ē"), Just("ē₂"), Just("ê"),
                Just("i"), Just("ī"), Just("į"), Just("į̄"),
                Just("ō"), Just("ô"), Just("ǭ"), Just("ǫ̂"),
                Just("u"), Just("ū"), Just("ų"),
                Just("þ"), Just("hw"), Just("kw"), Just("gw"),
                Just("h"), Just("f"), Just("p"), Just("t"), Just("k"),
                Just("b"), Just("d"), Just("g"), Just("s"), Just("z"),
                Just("m"), Just("n"), Just("l"), Just("r"), Just("j"), Just("w"),
            ],
            1..18
        ),
        with_asterisk in any::<bool>(),
        use_nfd in any::<bool>(),
        max_alternatives in 0u8..=16u8,
        sep in prop_oneof![
            Just(None),
            Just(Some(Separator::None)),
            Just(Some(Separator::Space)),
            Just(Some(Separator::SingleDot)),
            Just(Some(Separator::DoubleDot)),
            Just(Some(Separator::Cross)),
        ],
    ) {
        let alpha = Alphabet::builtin();
        let mut text = units.concat();
        if use_nfd {
            text = text.nfd().collect();
        }
        if with_asterisk {
            text.insert(0, '*');
        }

        let req = WriteRequest {
            text: &text,
            pairing: "gem-pro.elder-futhark",
            separator: sep,
            direction: None,
            max_alternatives,
            trace: true,
        };
        let r1 = alpha.write(&req).unwrap();
        let r2 = alpha.write(&req).unwrap();
        prop_assert_eq!(&r1, &r2);

        prop_assert!(!r1.text.is_empty());
        // *ng is one rune. Only a g of its own after it, as in *ng + *gw, is written ᚷ.
        let nggw_count = text.matches("nggw").count();
        for pair in r1.glyphs.windows(2) {
            if pair[0].char == Some('ᛜ') && pair[1].char == Some('ᚷ') {
                prop_assert!(
                    text[pair[0].input_span.start..].starts_with("nggw"),
                    "unexpected ᛜᚷ outside nggw in {text:?}: {:?}",
                    &text[pair[0].input_span.start..pair[1].input_span.end]
                );
            }
        }
        prop_assert_eq!(alpha.transliterate("elder-futhark", &r1.text).unwrap(), r1.transliteration);

        let mut prev_start = 0usize;
        for g in &r1.glyphs {
            prop_assert!(g.input_span.start < g.input_span.end);
            prop_assert!(g.input_span.end <= text.len());
            prop_assert!(g.input_span.start >= prev_start);
            prev_start = g.input_span.start;
        }

        prop_assert!(r1.alternatives.len() <= usize::from(max_alternatives));
        let mut seen = BTreeSet::new();
        seen.insert(r1.text.as_str());
        for alt in &r1.alternatives {
            prop_assert!(seen.insert(alt.text.as_str()));
            prop_assert!(alt.text.matches("ᛜᚷ").count() <= nggw_count);
            prop_assert_eq!(
                &alpha.transliterate("elder-futhark", &alt.text).unwrap(),
                &alt.transliteration
            );
        }
    }
}
