//! Integration tests for the Gothic alphabet and for Gothic written in the Elder Futhark.

use wurda_alphabet::{Alphabet, BasisKind, ReadRequest, WriteRequest};

const GOTHIC: &str = "got.gothic";
const RUNES: &str = "got.elder-futhark";

fn write(text: &str, pairing: &str) -> String {
    Alphabet::builtin()
        .write(&WriteRequest::new(text, pairing))
        .unwrap_or_else(|err| panic!("{text} ({pairing}): {err}"))
        .text
}

/// Headwords and forms as Wiktionary spells them, in Latin and in Gothic letters
/// (English Wiktionary via kaikki.org, dump 2026-10-01).
const WIKTIONARY_SPELLINGS: [(&str, &str); 20] = [
    ("wulfs", "𐍅𐌿𐌻𐍆𐍃"),
    ("hairus", "𐌷𐌰𐌹𐍂𐌿𐍃"),
    ("dags", "𐌳𐌰𐌲𐍃"),
    ("gards", "𐌲𐌰𐍂𐌳𐍃"),
    ("sunus", "𐍃𐌿𐌽𐌿𐍃"),
    ("guþ", "𐌲𐌿𐌸"),
    ("mēkeis", "𐌼𐌴𐌺𐌴𐌹𐍃"),
    ("qiþan", "𐌵𐌹𐌸𐌰𐌽"),
    ("giban", "𐌲𐌹𐌱𐌰𐌽"),
    ("ƕas", "𐍈𐌰𐍃"),
    ("jēr", "𐌾𐌴𐍂"),
    ("siggwan", "𐍃𐌹𐌲𐌲𐍅𐌰𐌽"),
    ("manna", "𐌼𐌰𐌽𐌽𐌰"),
    ("aiƕatundi", "𐌰𐌹𐍈𐌰𐍄𐌿𐌽𐌳𐌹"),
    ("athaban", "𐌰𐍄𐌷𐌰𐌱𐌰𐌽"),
    ("andhafjan", "𐌰𐌽𐌳𐌷𐌰𐍆𐌾𐌰𐌽"),
    ("xristus", "𐍇𐍂𐌹𐍃𐍄𐌿𐍃"),
    ("paska", "𐍀𐌰𐍃𐌺𐌰"),
    ("azgō", "𐌰𐌶𐌲𐍉"),
    ("brūþs", "𐌱𐍂𐌿𐌸𐍃"),
];

#[test]
fn writes_wiktionary_spellings_in_gothic_letters() {
    for (latin, gothic) in WIKTIONARY_SPELLINGS {
        assert_eq!(write(latin, GOTHIC), gothic, "{latin}");
    }
}

#[test]
fn length_diaeresis_and_case_do_not_change_the_letters() {
    assert_eq!(write("mekeis", GOTHIC), write("mēkeis", GOTHIC));
    assert_eq!(write("Wulfs", GOTHIC), write("wulfs", GOTHIC));
    assert_eq!(write("fraïtiþ", GOTHIC), write("fraitiþ", GOTHIC));
}

#[test]
fn gothic_letters_transliterate_both_ways() {
    let alphabet = Alphabet::builtin();
    for (latin, gothic) in WIKTIONARY_SPELLINGS {
        let plain = alphabet.transliterate("gothic", gothic).expect("latin");
        assert_eq!(
            alphabet
                .from_transliteration("gothic", &plain)
                .expect("gothic"),
            gothic,
            "{latin}"
        );
    }
    assert_eq!(
        alphabet.transliterate("gothic", "𐍈𐌰𐍃").expect("latin"),
        "ƕas"
    );
}

#[test]
fn reading_gothic_letters_offers_the_plain_spelling() {
    let reading = Alphabet::builtin()
        .read(
            &ReadRequest {
                runes: "𐍅𐌿𐌻𐍆𐍃",
                pairing: Some(GOTHIC),
                max_candidates: 10,
            },
            None,
        )
        .expect("read");
    assert_eq!(reading.transliteration, "wulfs");
    assert_eq!(reading.words[0].rune_key.as_str(), "gothic@1:wulfs");
    assert!(
        reading.words[0]
            .candidates
            .iter()
            .any(|c| c.text == "wulfs"),
        "{:?}",
        reading.words[0].candidates
    );
}

#[test]
fn gothic_letters_are_recognised_without_a_pairing() {
    let read = |runes: &str| {
        Alphabet::builtin().read(
            &ReadRequest {
                runes,
                pairing: None,
                max_candidates: 1,
            },
            None,
        )
    };
    let reading = read("𐍅𐌿𐌻𐍆𐍃").expect("Gothic letters");
    assert_eq!(reading.transliteration, "wulfs");
    assert!(read("𐍅𐌿𐌻𐍆ᛊ").is_err(), "two scripts in one word");
}

#[test]
fn every_letter_has_its_number() {
    let alphabet = Alphabet::builtin();
    let script = alphabet
        .scripts()
        .iter()
        .find(|s| s.id == "gothic")
        .expect("gothic script");
    let numbers: Vec<u16> = script
        .letters
        .iter()
        .map(|l| l.number.expect("number"))
        .collect();
    let expected: Vec<u16> = (1..=9)
        .chain((1..=9).map(|n| n * 10))
        .chain((1..=9).map(|n| n * 100))
        .collect();
    assert_eq!(numbers, expected);
    // The signs for 90 and 900 are numerals only.
    for (letter, number) in script.letters.iter().zip(&numbers) {
        assert_eq!(letter.sounds.is_empty(), matches!(*number, 90 | 900));
    }
}

/// The three finds widely accepted as Gothic or East Germanic, read as in the RuneS data
/// (<https://zenodo.org/records/17531311>): find 23 `(t)ilari(d)s`, find 22 `ranja`, and find 38
/// `(g)ut(ani 1?)[0-1?](wi 0-1?)h(a)i(l)ag`. The disputed eighth rune of the ring is left out.
#[test]
fn rune_convention_agrees_with_the_three_finds() {
    assert_eq!(write("tilarids", RUNES), "ᛏᛁᛚᚨᚱᛁᛞᛊ");
    assert_eq!(write("ranja", RUNES), "ᚱᚨᚾᛃᚨ");
    assert_eq!(write("gutani", RUNES), "ᚷᚢᛏᚨᚾᛁ");
    assert_eq!(write("hailag", RUNES), "ᚺᚨᛁᛚᚨᚷ");
}

#[test]
fn rune_spelling_is_marked_as_a_convention() {
    let alphabet = Alphabet::builtin();
    let rendering = alphabet
        .write(&WriteRequest::new("qiþan", RUNES))
        .expect("write");
    assert_eq!(rendering.text, "ᚲᚹᛁᚦᚨᚾ");
    assert_eq!(rendering.basis.kind, BasisKind::Convention);
    assert!(rendering.basis.text.contains("convention of Wurda"));
    assert_eq!(write("ƕas", RUNES), "ᚺᚹᚨᛊ");
    assert_eq!(write("xristus", RUNES), "ᚲᚱᛁᛊᛏᚢᛊ");
    let ortho = alphabet
        .orthography_profiles()
        .iter()
        .find(|o| o.id == "elder-futhark.gothic")
        .expect("orthography");
    assert_ne!(ortho.key_namespace(), "elder-futhark.early");
}
