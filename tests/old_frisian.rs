//! Integration tests for Old Frisian spelled in the futhorc.

use wurda_alphabet::{Alphabet, BasisKind, WriteRequest};

const PAIRING: &str = "ofs.anglo-frisian-futhorc";

fn write(text: &str) -> (String, Vec<String>) {
    let out = Alphabet::builtin()
        .write(&WriteRequest::new(text, PAIRING))
        .unwrap_or_else(|e| panic!("{text}: {e}"));
    let alternatives = out.alternatives.iter().map(|a| a.text.clone()).collect();
    (out.text, alternatives)
}

#[test]
fn writes_words_from_the_frisian_finds() {
    for (word, runes) in [
        ("kobu", "ᚳᚩᛒᚢ"),           // Toornwerd, EROFris-NL-4
        ("skanomodu", "ᛋᚳᚪᚾᚩᛗᚩᛞᚢ"), // PreOE/PreOFris-GB-71
        ("hada", "ᚻᚪᛞᚪ"),           // Harlingen, PreOFris-NL-6
        ("katæ", "ᚳᚪᛏᚫ"),           // Southampton, OE/EROFris-GB-75
        ("æniwulufu", "ᚫᚾᛁᚹᚢᛚᚢᚠᚢ"), // Folkestone, EROFris-GB-5
        ("adujislu", "ᚪᛞᚢᛡᛁᛋᛚᚢ"),   // Westeremden, PreOFris/EROFRis-NL-21
    ] {
        assert_eq!(write(word).0, runes, "{word}");
    }
}

#[test]
fn writes_dictionary_words() {
    for (word, runes) in [
        ("kening", "ᚳᛖᚾᛁᛝ"),
        ("hūs", "ᚻᚢᛋ"),
        ("thing", "ᚦᛁᛝ"),
        ("nacht", "ᚾᚪᚻᛏ"),
        ("jeva", "ᛡᛖᚠᚪ"),
        ("sex", "ᛋᛖᚻᛋ"),
    ] {
        assert_eq!(write(word).0, runes, "{word}");
    }
    assert!(write("kening").1.contains(&"ᚳᛖᚾᛁᚾᚷ".to_owned()));
    assert!(write("jeva").1.contains(&"ᚷᛖᚠᚪ".to_owned()));
}

#[test]
fn spellings_of_one_word_give_the_same_runes() {
    for (typed, same) in [
        ("iung", "jung"),
        ("skelda", "schelda"),
        ("sziurke", "tziurke"),
        ("quek", "kwek"),
        ("fêmne", "fēmne"),
        ("jeva", "jefa"),
    ] {
        assert_eq!(write(typed).0, write(same).0, "{typed}");
    }
    assert!(write("iung").1.contains(&"ᛁᚢᛝ".to_owned()));
    // i inside a word or before a consonant stays i.
    assert_eq!(write("thianost").0, "ᚦᛁᚪᚾᚩᛋᛏ");
    assert_eq!(write("irthe").0, "ᛁᚱᚦᛖ");
}

#[test]
fn basis_says_that_the_rendering_is_a_convention() {
    let out = Alphabet::builtin()
        .write(&WriteRequest::new("kening", PAIRING))
        .unwrap();
    assert_eq!(out.basis.kind, BasisKind::Convention);
    assert!(out.basis.text.contains("convention"));
}
