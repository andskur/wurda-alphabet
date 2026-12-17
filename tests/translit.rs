//! Integration and property tests for SF-363: Elder Futhark transliteration profile.

use proptest::prelude::*;
use wurda_alphabet::{Alphabet, AlphabetError, Direction, Separator, Span};

const ALL_RUNES: &[char] = &[
    'ᚠ', 'ᚢ', 'ᚦ', 'ᚨ', 'ᚱ', 'ᚲ', 'ᚷ', 'ᚹ', 'ᚺ', 'ᚾ', 'ᛁ', 'ᛃ', 'ᛇ', 'ᛈ', 'ᛉ', 'ᛊ', 'ᛏ', 'ᛒ', 'ᛖ',
    'ᛗ', 'ᛚ', 'ᛜ', 'ᛟ', 'ᛞ',
];

const ALL_RUNE_AND_SEP_TOKENS: &[char] = &[
    'ᚠ', 'ᚢ', 'ᚦ', 'ᚨ', 'ᚱ', 'ᚲ', 'ᚷ', 'ᚹ', 'ᚺ', 'ᚾ', 'ᛁ', 'ᛃ', 'ᛇ', 'ᛈ', 'ᛉ', 'ᛊ', 'ᛏ', 'ᛒ', 'ᛖ',
    'ᛗ', 'ᛚ', 'ᛜ', 'ᛟ', 'ᛞ', '᛫', '᛬', '᛭', ' ',
];

const ALL_CANONICAL_LATIN: &[&str] = &[
    "f", "u", "þ", "a", "r", "k", "g", "w", "h", "n", "i", "j", "ï", "p", "z", "s", "t", "b", "e",
    "m", "l", "ŋ", "o", "d", "·", ":", "+", " ",
];

#[test]
fn transliterate_and_from_transliteration_cover_all_24_letters_and_separators() {
    let alpha = Alphabet::builtin();
    let tr = &alpha.transliteration_profiles()[0];
    assert_eq!(tr.id, "elder-futhark.standard");
    assert_eq!(tr.mapping.len(), 24);
    assert_eq!(tr.separator.len(), 3);

    for token in ALL_RUNE_AND_SEP_TOKENS {
        let s = token.to_string();
        let latin = alpha.transliterate("elder-futhark", &s).unwrap();
        let back = alpha.from_transliteration("elder-futhark", &latin).unwrap();
        assert_eq!(back, s, "round-trip failed for '{s}' -> '{latin}'");
    }

    assert_eq!(alpha.transliterate("elder-futhark", "").unwrap(), "");
    assert_eq!(alpha.from_transliteration("elder-futhark", "").unwrap(), "");
}

#[test]
fn kylver_row_vimose_and_gallehus_transliterate_accurately() {
    let alpha = Alphabet::builtin();

    // Kylver stone row order from docs/spec.md (p before ï, d before o).
    let kylver_latin = "f u þ a r k g w h n i j p ï z s t b e m l ŋ d o";
    let kylver_runes = "ᚠ ᚢ ᚦ ᚨ ᚱ ᚲ ᚷ ᚹ ᚺ ᚾ ᛁ ᛃ ᛈ ᛇ ᛉ ᛊ ᛏ ᛒ ᛖ ᛗ ᛚ ᛜ ᛞ ᛟ";
    assert_eq!(
        alpha.transliterate("elder-futhark", kylver_runes).unwrap(),
        kylver_latin
    );
    assert_eq!(
        alpha
            .from_transliteration("elder-futhark", kylver_latin)
            .unwrap(),
        kylver_runes
    );

    // Also verify script kylver row_orders matches kylver_runes when joined with spaces.
    let script = &alpha.scripts()[0];
    let kylver_from_script: String = script
        .row_orders
        .get("kylver")
        .unwrap()
        .iter()
        .map(|id| {
            script
                .letters
                .iter()
                .find(|l| &l.id == id)
                .unwrap()
                .char
                .as_deref()
                .unwrap()
        })
        .collect::<Vec<_>>()
        .join(" ");
    assert_eq!(kylver_from_script, kylver_runes);
    assert_eq!(
        alpha
            .transliterate("elder-futhark", &kylver_from_script)
            .unwrap(),
        kylver_latin
    );

    // Vimose comb.
    assert_eq!(
        alpha.transliterate("elder-futhark", "ᚺᚨᚱᛃᚨ").unwrap(),
        "harja"
    );
    assert_eq!(
        alpha
            .from_transliteration("elder-futhark", "harja")
            .unwrap(),
        "ᚺᚨᚱᛃᚨ"
    );

    // Gallehus horn with spaces and with dividers.
    let gallehus_runes = "ᛖᚲ ᚺᛚᛖᚹᚨᚷᚨᛊᛏᛁᛉ ᚺᛟᛚᛏᛁᛃᚨᛉ ᚺᛟᚱᚾᚨ ᛏᚨᚹᛁᛞᛟ";
    let gallehus_latin = "ek hlewagastiz holtijaz horna tawido";
    assert_eq!(
        alpha
            .transliterate("elder-futhark", gallehus_runes)
            .unwrap(),
        gallehus_latin
    );
    assert_eq!(
        alpha
            .from_transliteration("elder-futhark", gallehus_latin)
            .unwrap(),
        gallehus_runes
    );
    assert_eq!(
        alpha
            .transliterate("elder-futhark", "ᛖᚲ᛬ᚺᛚᛖᚹᚨᚷᚨᛊᛏᛁᛉ᛫ᚺᛟᚱᚾᚨ᛭ᛏᚨᚹᛁᛞᛟ")
            .unwrap(),
        "ek:hlewagastiz·horna+tawido"
    );
    assert_eq!(
        alpha
            .from_transliteration("elder-futhark", "ek:hlewagastiz·horna+tawido")
            .unwrap(),
        "ᛖᚲ᛬ᚺᛚᛖᚹᚨᚷᚨᛊᛏᛁᛉ᛫ᚺᛟᚱᚾᚨ᛭ᛏᚨᚹᛁᛞᛟ"
    );
}

#[test]
fn accepted_variants_variant_runes_typed_separators_nfc_and_direction_helpers() {
    let alpha = Alphabet::builtin();

    // Accepted Latin inputs: `R` -> `ᛉ` (distinct from `r` -> `ᚱ`), `ng` -> `ᛜ`.
    assert_eq!(
        alpha
            .from_transliteration("elder-futhark", "hlewagastiR")
            .unwrap(),
        "ᚺᛚᛖᚹᚨᚷᚨᛊᛏᛁᛉ"
    );
    assert_eq!(
        alpha
            .from_transliteration("elder-futhark", "ingwaz")
            .unwrap(),
        "ᛁᛜᚹᚨᛉ"
    );
    // Documented ng alias behavior on adjacent ᚾ + ᚷ.
    assert_eq!(alpha.transliterate("elder-futhark", "ᚾᚷ").unwrap(), "ng");
    assert_eq!(
        alpha.from_transliteration("elder-futhark", "ng").unwrap(),
        "ᛜ"
    );

    // Variant rune double-bar hagalaz (ᚻ) transliterates to `h`.
    assert_eq!(
        alpha.transliterate("elder-futhark", "ᚻᚨᚱᛃᚨ").unwrap(),
        "harja"
    );

    // Typed separator input aliases `:` and `·`.
    assert_eq!(
        alpha
            .transliterate("elder-futhark", "ᚺᚨᚱᛃᚨ:ᚺᚨᚱᛃᚨ·ᚺᚨᚱᛃᚨ")
            .unwrap(),
        "harja:harja·harja"
    );

    // Decomposed NFD Latin input (`i\u{0308}`) normalizes to NFC `ï` -> `ᛇ`.
    assert_eq!(
        alpha
            .from_transliteration("elder-futhark", "i\u{0308}")
            .unwrap(),
        "ᛇ"
    );

    // Separator and Direction helpers.
    assert_eq!(Separator::None.as_rune_char(), None);
    assert_eq!(Separator::Space.as_rune_char(), Some(' '));
    assert_eq!(Separator::SingleDot.as_rune_char(), Some('᛫'));
    assert_eq!(Separator::DoubleDot.as_rune_char(), Some('᛬'));
    assert_eq!(Separator::Cross.as_rune_char(), Some('᛭'));

    assert_eq!(Separator::None.as_translit_str(), "");
    assert_eq!(Separator::Space.as_translit_str(), " ");
    assert_eq!(Separator::SingleDot.as_translit_str(), "·");
    assert_eq!(Separator::DoubleDot.as_translit_str(), ":");
    assert_eq!(Separator::Cross.as_translit_str(), "+");

    assert_eq!(Direction::Ltr.as_hint_str(), "ltr");
    assert_eq!(Direction::Rtl.as_hint_str(), "rtl");
    assert_eq!(Direction::Boustrophedon.as_hint_str(), "boustrophedon");
}

#[test]
fn transliteration_errors_report_unknown_script_and_character_spans() {
    let alpha = Alphabet::builtin();

    let err = alpha.transliterate("unknown-script", "").unwrap_err();
    assert_eq!(err.code(), "unknown_script");

    let err = alpha
        .from_transliteration("unknown-script", "")
        .unwrap_err();
    assert_eq!(err.code(), "unknown_script");

    let err = alpha.transliterate("elder-futhark", "ᚺ?ᚨ").unwrap_err();
    assert_eq!(
        err,
        AlphabetError::UnknownCharacter {
            character: '?',
            span: Span::new(3, 4),
        }
    );

    let err = alpha
        .from_transliteration("elder-futhark", "haq")
        .unwrap_err();
    assert_eq!(
        err,
        AlphabetError::UnknownCharacter {
            character: 'q',
            span: Span::new(2, 3),
        }
    );
}

#[cfg(feature = "authoring")]
#[test]
fn duplicate_or_colliding_translit_tokens_fail_integrity() {
    use wurda_alphabet::authoring::{
        AuthoringErrorKind, AuthoringInputs, compile_rule_pack_from_inputs,
    };

    let valid_sources = include_str!("../data/sources.toml");
    let valid_basis = include_str!("../data/basis.toml");
    let valid_sounds = include_str!("../data/sounds.toml");
    let valid_script = include_str!("../data/scripts/elder-futhark.toml");
    let valid_phonology = include_str!("../data/phonology/gem-pro.wiktionary.toml");
    let valid_orthography = include_str!("../data/orthography/elder-futhark.early.toml");
    let valid_pairings = include_str!("../data/pairings.toml");

    let dup_output = r#"
format_version = 1
id = "elder-futhark.standard"
version = "1.0.0"
script = "elder-futhark"
[[mapping]]
letter = "elder.fehu"
output = "f"
[[mapping]]
letter = "elder.uruz"
output = "f"
"#;
    let inputs = AuthoringInputs {
        sources: ("sources.toml", valid_sources),
        basis: ("basis.toml", valid_basis),
        sounds: ("sounds.toml", valid_sounds),
        pairings: ("pairings.toml", valid_pairings),
        scripts: &[("scripts/elder-futhark.toml", valid_script)],
        phonology: &[("phonology/gem-pro.wiktionary.toml", valid_phonology)],
        orthography: &[("orthography/elder-futhark.early.toml", valid_orthography)],
        transliteration: &[("translit/elder-futhark.standard.toml", dup_output)],
    };
    let err = compile_rule_pack_from_inputs("2026.12.3", &inputs).unwrap_err();
    assert_eq!(err.kind, AuthoringErrorKind::Integrity);
    assert!(err.field.contains("mapping[1].output"), "{err}");

    let colliding_accepted = r#"
format_version = 1
id = "elder-futhark.standard"
version = "1.0.0"
script = "elder-futhark"
[[mapping]]
letter = "elder.fehu"
output = "f"
[[mapping]]
letter = "elder.uruz"
output = "u"
accepted = ["f"]
"#;
    let inputs = AuthoringInputs {
        sources: ("sources.toml", valid_sources),
        basis: ("basis.toml", valid_basis),
        sounds: ("sounds.toml", valid_sounds),
        pairings: ("pairings.toml", valid_pairings),
        scripts: &[("scripts/elder-futhark.toml", valid_script)],
        phonology: &[("phonology/gem-pro.wiktionary.toml", valid_phonology)],
        orthography: &[("orthography/elder-futhark.early.toml", valid_orthography)],
        transliteration: &[("translit/elder-futhark.standard.toml", colliding_accepted)],
    };
    let err = compile_rule_pack_from_inputs("2026.12.3", &inputs).unwrap_err();
    assert_eq!(err.kind, AuthoringErrorKind::Integrity);
    assert!(err.field.contains("mapping[1].accepted[0]"), "{err}");
}

proptest! {
    #[test]
    fn every_rune_sequence_without_ng_pair_round_trips(
        indices in prop::collection::vec(0..ALL_RUNE_AND_SEP_TOKENS.len(), 0..128)
    ) {
        let alpha = Alphabet::builtin();
        let runes: String = indices.into_iter().map(|i| ALL_RUNE_AND_SEP_TOKENS[i]).collect();
        // Exclude adjacent ᚾ + ᚷ, which transliterates to "ng" and maps to ᛜ via accepted=["ng"].
        prop_assume!(!runes.contains("ᚾᚷ"));

        let latin = alpha.transliterate("elder-futhark", &runes).unwrap();
        let round_tripped = alpha.from_transliteration("elder-futhark", &latin).unwrap();
        prop_assert_eq!(round_tripped, runes);
    }

    #[test]
    fn any_rune_sequence_transliterates_idempotently(
        indices in prop::collection::vec(0..ALL_RUNE_AND_SEP_TOKENS.len(), 0..128)
    ) {
        let alpha = Alphabet::builtin();
        let runes: String = indices.into_iter().map(|i| ALL_RUNE_AND_SEP_TOKENS[i]).collect();
        let latin = alpha.transliterate("elder-futhark", &runes).unwrap();
        let back = alpha.from_transliteration("elder-futhark", &latin).unwrap();
        let latin_again = alpha.transliterate("elder-futhark", &back).unwrap();
        if runes.contains("ᚾᚷ") {
            // ᚾᚷ -> "ng" -> ᛜ -> "ŋ"
            prop_assert_eq!(
                alpha.from_transliteration("elder-futhark", &latin_again).unwrap(),
                back
            );
        } else {
            prop_assert_eq!(back, runes);
            prop_assert_eq!(latin_again, latin);
        }
    }

    #[test]
    fn every_canonical_latin_sequence_round_trips(
        indices in prop::collection::vec(0..ALL_CANONICAL_LATIN.len(), 0..128)
    ) {
        let alpha = Alphabet::builtin();
        let latin: String = indices.into_iter().map(|i| ALL_CANONICAL_LATIN[i]).collect();
        prop_assume!(!latin.contains("ng"));

        let runes = alpha.from_transliteration("elder-futhark", &latin).unwrap();
        let round_tripped = alpha.transliterate("elder-futhark", &runes).unwrap();
        prop_assert_eq!(round_tripped, latin);
    }

    #[test]
    fn every_pure_rune_word_round_trips_without_ng_pair(
        indices in prop::collection::vec(0..ALL_RUNES.len(), 1..64)
    ) {
        let alpha = Alphabet::builtin();
        let runes: String = indices.into_iter().map(|i| ALL_RUNES[i]).collect();
        prop_assume!(!runes.contains("ᚾᚷ"));

        let latin = alpha.transliterate("elder-futhark", &runes).unwrap();
        let back = alpha.from_transliteration("elder-futhark", &latin).unwrap();
        prop_assert_eq!(back, runes);
    }
}
