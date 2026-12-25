//! Integration and property tests for Elder Futhark transliteration profile.

use proptest::prelude::*;
use wurda_alphabet::{Alphabet, AlphabetError, Span};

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
fn transliterate_and_strict_from_transliteration_cover_all_24_letters_and_separators() {
    let alpha = Alphabet::builtin();
    let tr = alpha
        .transliteration_profiles()
        .iter()
        .find(|t| t.id == "elder-futhark.standard")
        .unwrap();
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
    assert_eq!(
        alpha
            .from_transliteration_lenient("elder-futhark", "")
            .unwrap(),
        ""
    );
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
fn strict_inverse_vs_lenient_aliases_variant_runes_typed_separators_and_nfd() {
    let alpha = Alphabet::builtin();

    // Strict `from_transliteration` is the exact 1-to-1 inverse of `transliterate`,
    // so `ᛁᚾᚷᚹᚨᛉ` (eld.ng-split) round-trips losslessly without collapsing to `ᛜ`.
    let split_latin = alpha.transliterate("elder-futhark", "ᛁᚾᚷᚹᚨᛉ").unwrap();
    assert_eq!(split_latin, "ingwaz");
    assert_eq!(
        alpha
            .from_transliteration("elder-futhark", &split_latin)
            .unwrap(),
        "ᛁᚾᚷᚹᚨᛉ"
    );
    assert_eq!(
        alpha
            .from_transliteration("elder-futhark", "hlewagastiR")
            .unwrap_err(),
        AlphabetError::UnknownCharacter {
            character: 'R',
            span: Span::new(10, 11),
        }
    );

    // Lenient `from_transliteration_lenient` accepts scholarly aliases `ng` -> `ᛜ` and `R` -> `ᛉ`.
    assert_eq!(
        alpha
            .from_transliteration_lenient("elder-futhark", "ingwaz")
            .unwrap(),
        "ᛁᛜᚹᚨᛉ"
    );
    assert_eq!(
        alpha
            .from_transliteration_lenient("elder-futhark", "hlewagastiR")
            .unwrap(),
        "ᚺᛚᛖᚹᚨᚷᚨᛊᛏᛁᛉ"
    );
    assert_eq!(
        alpha
            .from_transliteration_lenient("elder-futhark", "ng")
            .unwrap(),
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

    // NFD decomposed `i\u{0308}` composes to NFC `ï` -> `ᛇ`, while unmapped combining
    // sequences report the first undecodable combining mark with its exact caller byte
    // span consistently across both NFC and NFD inputs.
    assert_eq!(
        alpha
            .from_transliteration("elder-futhark", "i\u{0308}")
            .unwrap(),
        "ᛇ"
    );
    assert_eq!(
        alpha
            .from_transliteration("elder-futhark", "i\u{0308}q")
            .unwrap_err(),
        AlphabetError::UnknownCharacter {
            character: 'q',
            span: Span::new(3, 4),
        }
    );
    assert_eq!(
        alpha
            .from_transliteration_lenient("elder-futhark", "i\u{0308}q")
            .unwrap_err(),
        AlphabetError::UnknownCharacter {
            character: 'q',
            span: Span::new(3, 4),
        }
    );
    // NFC "a\u{0331}" and NFD "a\u{0308}" both match 'a' and report the combining mark at 1..3.
    assert_eq!(
        alpha
            .from_transliteration("elder-futhark", "a\u{0331}")
            .unwrap_err(),
        AlphabetError::UnknownCharacter {
            character: '\u{0331}',
            span: Span::new(1, 3),
        }
    );
    assert_eq!(
        alpha
            .from_transliteration("elder-futhark", "a\u{0308}")
            .unwrap_err(),
        AlphabetError::UnknownCharacter {
            character: '\u{0308}',
            span: Span::new(1, 3),
        }
    );
    assert_eq!(
        alpha
            .from_transliteration_lenient("elder-futhark", "a\u{0308}")
            .unwrap_err(),
        AlphabetError::UnknownCharacter {
            character: '\u{0308}',
            span: Span::new(1, 3),
        }
    );
    // NFD + extra mark "ka\u{0308}\u{0331}" reports U+0308 at 2..4.
    assert_eq!(
        alpha
            .from_transliteration("elder-futhark", "ka\u{0308}\u{0331}")
            .unwrap_err(),
        AlphabetError::UnknownCharacter {
            character: '\u{0308}',
            span: Span::new(2, 4),
        }
    );
    // Unmapped base with combining mark "q\u{0308}" reports 'q' at 0..1; precomposed "ä" reports 'ä' at 0..2.
    assert_eq!(
        alpha
            .from_transliteration("elder-futhark", "q\u{0308}")
            .unwrap_err(),
        AlphabetError::UnknownCharacter {
            character: 'q',
            span: Span::new(0, 1),
        }
    );
    assert_eq!(
        alpha
            .from_transliteration("elder-futhark", "ä")
            .unwrap_err(),
        AlphabetError::UnknownCharacter {
            character: 'ä',
            span: Span::new(0, 2),
        }
    );
}

#[test]
fn transliteration_errors_and_whitespace_policy() {
    let alpha = Alphabet::builtin();

    assert_eq!(
        alpha
            .transliterate("unknown-script", "")
            .unwrap_err()
            .code(),
        "unknown_script"
    );
    assert_eq!(
        alpha
            .from_transliteration("unknown-script", "")
            .unwrap_err()
            .code(),
        "unknown_script"
    );
    assert_eq!(
        alpha
            .from_transliteration_lenient("unknown-script", "")
            .unwrap_err()
            .code(),
        "unknown_script"
    );

    assert_eq!(
        alpha.transliterate("elder-futhark", "ᚺ?ᚨ").unwrap_err(),
        AlphabetError::UnknownCharacter {
            character: '?',
            span: Span::new(3, 4),
        }
    );
    assert_eq!(
        alpha
            .from_transliteration("elder-futhark", "haq")
            .unwrap_err(),
        AlphabetError::UnknownCharacter {
            character: 'q',
            span: Span::new(2, 3),
        }
    );

    // Only ASCII space ' ' is allowed; tab, newline, and NBSP return unknown_character.
    for ws in ['\t', '\n', '\u{00A0}'] {
        let rune_input = format!("ᚺ{ws}ᚨ");
        assert_eq!(
            alpha
                .transliterate("elder-futhark", &rune_input)
                .unwrap_err(),
            AlphabetError::UnknownCharacter {
                character: ws,
                span: Span::new(3, 3 + ws.len_utf8()),
            }
        );
        let latin_input = format!("h{ws}a");
        assert_eq!(
            alpha
                .from_transliteration("elder-futhark", &latin_input)
                .unwrap_err(),
            AlphabetError::UnknownCharacter {
                character: ws,
                span: Span::new(1, 1 + ws.len_utf8()),
            }
        );
        assert_eq!(
            alpha
                .from_transliteration_lenient("elder-futhark", &latin_input)
                .unwrap_err(),
            AlphabetError::UnknownCharacter {
                character: ws,
                span: Span::new(1, 1 + ws.len_utf8()),
            }
        );
    }
}

#[cfg(feature = "authoring")]
#[test]
fn invalid_translit_profiles_fail_integrity_naming_offending_field() {
    use wurda_alphabet::authoring::{
        AuthoringErrorKind, AuthoringInputs, compile_rule_pack_from_inputs,
    };

    let valid_sources = include_str!("../data/sources.toml");
    let valid_basis = include_str!("../data/basis.toml");
    let valid_sounds = include_str!("../data/sounds.toml");
    let valid_phonology = include_str!("../data/phonology/gem-pro.wiktionary.toml");
    let valid_pairings = include_str!("../data/pairings.toml");

    // Compact 2-letter (plus optional 3rd-letter) script fixtures for focused translit tests.
    let two_letter_script = r#"
format_version = 1
id = "elder-futhark"
name = "Elder Futhark"
[[separator]]
id = "single-dot"
char = "᛫"
[[separator]]
id = "double-dot"
char = "᛬"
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
accepted_translit = ["H"]
sounds = ["x"]
names = [{ name = "*hagalaz", language = "gem-pro", source = "wikipedia-elder-futhark" }]
sources = ["wikipedia-elder-futhark"]
"#;
    let two_letter_ortho = r#"
format_version = 1
id = "elder-futhark.early"
version = "1.0.0"
script = "elder-futhark"
period = { from = 150, to = 500 }
[[rule]]
id = "eld.test"
stage = "cluster"
note = "Test."
match = [{ sound = "a" }]
action = "delete"
mode = "default"
status = "attested"
check = "pending"
sources = ["rundata"]
"#;

    let compile = |translit_slices: &[(&str, &str)]| {
        let inputs = AuthoringInputs {
            sources: ("sources.toml", valid_sources),
            basis: ("basis.toml", valid_basis),
            sounds: ("sounds.toml", valid_sounds),
            pairings: ("pairings.toml", valid_pairings),
            scripts: &[("scripts/elder-futhark.toml", two_letter_script)],
            phonology: &[("phonology/gem-pro.wiktionary.toml", valid_phonology)],
            orthography: &[("orthography/elder-futhark.early.toml", two_letter_ortho)],
            transliteration: translit_slices,
        };
        compile_rule_pack_from_inputs("2026.12.3", &inputs).unwrap_err()
    };

    // 1. Duplicate mapping.letter.
    let err = compile(&[(
        "translit/elder-futhark.standard.toml",
        r#"
format_version = 1
id = "elder-futhark.standard"
version = "1.0.0"
script = "elder-futhark"
[[mapping]]
letter = "elder.ansuz"
output = "a"
[[mapping]]
letter = "elder.ansuz"
output = "a"
"#,
    )]);
    assert_eq!(err.kind, AuthoringErrorKind::Integrity);
    assert_eq!(err.field, "mapping[1].letter");

    // 2. Mismatched mapping.output vs script letter translit.
    let err = compile(&[(
        "translit/elder-futhark.standard.toml",
        r#"
format_version = 1
id = "elder-futhark.standard"
version = "1.0.0"
script = "elder-futhark"
[[mapping]]
letter = "elder.ansuz"
output = "x"
[[mapping]]
letter = "elder.hagalaz"
output = "h"
accepted = ["H"]
"#,
    )]);
    assert_eq!(err.kind, AuthoringErrorKind::Integrity);
    assert_eq!(err.field, "mapping[0].output");

    // 3. Mismatched mapping.accepted vs script letter accepted_translit.
    let err = compile(&[(
        "translit/elder-futhark.standard.toml",
        r#"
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
accepted = ["X"]
"#,
    )]);
    assert_eq!(err.kind, AuthoringErrorKind::Integrity);
    assert_eq!(err.field, "mapping[1].accepted");

    // 4. Omitted coded letter from script.
    let err = compile(&[(
        "translit/elder-futhark.standard.toml",
        r#"
format_version = 1
id = "elder-futhark.standard"
version = "1.0.0"
script = "elder-futhark"
[[mapping]]
letter = "elder.ansuz"
output = "a"
"#,
    )]);
    assert_eq!(err.kind, AuthoringErrorKind::Integrity);
    assert_eq!(err.field, "mapping");

    // 5. Duplicate separator.char.
    let err = compile(&[(
        "translit/elder-futhark.standard.toml",
        r#"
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
accepted = ["H"]
[[separator]]
char = "᛫"
output = "·"
[[separator]]
char = "᛫"
output = ":"
"#,
    )]);
    assert_eq!(err.kind, AuthoringErrorKind::Integrity);
    assert_eq!(err.field, "separator[1].char");

    // 6. Separator output colliding with letter output.
    let err = compile(&[(
        "translit/elder-futhark.standard.toml",
        r#"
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
accepted = ["H"]
[[separator]]
char = "᛫"
output = "a"
"#,
    )]);
    assert_eq!(err.kind, AuthoringErrorKind::Integrity);
    assert_eq!(err.field, "separator[0].output");

    // 7. Separator accepted colliding with letter/separator token.
    let err = compile(&[(
        "translit/elder-futhark.standard.toml",
        r#"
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
accepted = ["H"]
[[separator]]
char = "᛫"
output = "·"
accepted = ["H"]
"#,
    )]);
    assert_eq!(err.kind, AuthoringErrorKind::Integrity);
    assert_eq!(err.field, "separator[0].accepted[0]");

    // 8. Multiple transliteration profiles per script rejected.
    let valid_two_letter_tr = r#"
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
accepted = ["H"]
"#;
    let extra_tr = r#"
format_version = 1
id = "elder-futhark.alt"
version = "1.0.0"
script = "elder-futhark"
[[mapping]]
letter = "elder.ansuz"
output = "a"
[[mapping]]
letter = "elder.hagalaz"
output = "h"
accepted = ["H"]
"#;
    let err = compile(&[
        ("translit/elder-futhark.standard.toml", valid_two_letter_tr),
        ("translit/elder-futhark.alt.toml", extra_tr),
    ]);
    assert_eq!(err.kind, AuthoringErrorKind::Integrity);
    assert_eq!(err.file, "translit/elder-futhark.alt.toml");
    assert_eq!(err.field, "script");

    // 9. Duplicate output, accepted colliding with output, and non-prefix-free strict outputs (`a`, `ab`, `ba`).
    let non_prefix_free_script = r#"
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
translit = "ab"
sounds = ["x"]
names = [{ name = "*hagalaz", language = "gem-pro", source = "wikipedia-elder-futhark" }]
sources = ["wikipedia-elder-futhark"]
[[letter]]
id = "elder.dagaz"
char = "ᛞ"
translit = "ba"
sounds = ["d"]
names = [{ name = "*dagaz", language = "gem-pro", source = "wikipedia-elder-futhark" }]
sources = ["wikipedia-elder-futhark"]
"#;
    let non_prefix_free_inputs = AuthoringInputs {
        sources: ("sources.toml", valid_sources),
        basis: ("basis.toml", valid_basis),
        sounds: ("sounds.toml", valid_sounds),
        pairings: ("pairings.toml", valid_pairings),
        scripts: &[("scripts/elder-futhark.toml", non_prefix_free_script)],
        phonology: &[("phonology/gem-pro.wiktionary.toml", valid_phonology)],
        orthography: &[("orthography/elder-futhark.early.toml", two_letter_ortho)],
        transliteration: &[(
            "translit/elder-futhark.standard.toml",
            r#"
format_version = 1
id = "elder-futhark.standard"
version = "1.0.0"
script = "elder-futhark"
[[mapping]]
letter = "elder.ansuz"
output = "a"
[[mapping]]
letter = "elder.hagalaz"
output = "ab"
[[mapping]]
letter = "elder.dagaz"
output = "ba"
"#,
        )],
    };
    let err = compile_rule_pack_from_inputs("2026.12.3", &non_prefix_free_inputs).unwrap_err();
    assert_eq!(err.kind, AuthoringErrorKind::Integrity);
    assert_eq!(err.field, "mapping[1].output");

    let dup_output_script = r#"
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
translit = "a"
sounds = ["x"]
names = [{ name = "*hagalaz", language = "gem-pro", source = "wikipedia-elder-futhark" }]
sources = ["wikipedia-elder-futhark"]
"#;
    let dup_inputs = AuthoringInputs {
        sources: ("sources.toml", valid_sources),
        basis: ("basis.toml", valid_basis),
        sounds: ("sounds.toml", valid_sounds),
        pairings: ("pairings.toml", valid_pairings),
        scripts: &[("scripts/elder-futhark.toml", dup_output_script)],
        phonology: &[("phonology/gem-pro.wiktionary.toml", valid_phonology)],
        orthography: &[("orthography/elder-futhark.early.toml", two_letter_ortho)],
        transliteration: &[(
            "translit/elder-futhark.standard.toml",
            r#"
format_version = 1
id = "elder-futhark.standard"
version = "1.0.0"
script = "elder-futhark"
[[mapping]]
letter = "elder.ansuz"
output = "a"
[[mapping]]
letter = "elder.hagalaz"
output = "a"
"#,
        )],
    };
    let err = compile_rule_pack_from_inputs("2026.12.3", &dup_inputs).unwrap_err();
    assert_eq!(err.kind, AuthoringErrorKind::Integrity);
    assert_eq!(err.field, "mapping[1].output");

    let colliding_acc_script = r#"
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
accepted_translit = ["a"]
sounds = ["x"]
names = [{ name = "*hagalaz", language = "gem-pro", source = "wikipedia-elder-futhark" }]
sources = ["wikipedia-elder-futhark"]
"#;
    let acc_inputs = AuthoringInputs {
        sources: ("sources.toml", valid_sources),
        basis: ("basis.toml", valid_basis),
        sounds: ("sounds.toml", valid_sounds),
        pairings: ("pairings.toml", valid_pairings),
        scripts: &[("scripts/elder-futhark.toml", colliding_acc_script)],
        phonology: &[("phonology/gem-pro.wiktionary.toml", valid_phonology)],
        orthography: &[("orthography/elder-futhark.early.toml", two_letter_ortho)],
        transliteration: &[(
            "translit/elder-futhark.standard.toml",
            r#"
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
accepted = ["a"]
"#,
        )],
    };
    let err = compile_rule_pack_from_inputs("2026.12.3", &acc_inputs).unwrap_err();
    assert_eq!(err.kind, AuthoringErrorKind::Integrity);
    assert_eq!(err.field, "mapping[1].accepted[0]");
}

proptest! {
    #[test]
    fn every_rune_and_separator_sequence_round_trips_unconditionally(
        indices in prop::collection::vec(0..ALL_RUNE_AND_SEP_TOKENS.len(), 0..128)
    ) {
        let alpha = Alphabet::builtin();
        let runes: String = indices.into_iter().map(|i| ALL_RUNE_AND_SEP_TOKENS[i]).collect();

        let latin = alpha.transliterate("elder-futhark", &runes).unwrap();
        let round_tripped = alpha.from_transliteration("elder-futhark", &latin).unwrap();
        prop_assert_eq!(round_tripped, runes);
    }

    #[test]
    fn every_canonical_latin_sequence_round_trips_unconditionally(
        indices in prop::collection::vec(0..ALL_CANONICAL_LATIN.len(), 0..128)
    ) {
        let alpha = Alphabet::builtin();
        let latin: String = indices.into_iter().map(|i| ALL_CANONICAL_LATIN[i]).collect();

        let runes = alpha.from_transliteration("elder-futhark", &latin).unwrap();
        let round_tripped = alpha.transliterate("elder-futhark", &runes).unwrap();
        prop_assert_eq!(round_tripped, latin);
    }

    #[test]
    fn every_pure_rune_word_round_trips_unconditionally(
        indices in prop::collection::vec(0..ALL_RUNES.len(), 1..64)
    ) {
        let alpha = Alphabet::builtin();
        let runes: String = indices.into_iter().map(|i| ALL_RUNES[i]).collect();

        let latin = alpha.transliterate("elder-futhark", &runes).unwrap();
        let back = alpha.from_transliteration("elder-futhark", &latin).unwrap();
        prop_assert_eq!(back, runes);
    }
}
