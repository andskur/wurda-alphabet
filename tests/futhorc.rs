//! Integration tests for the Anglo-Saxon and Frisian futhorc and the Old English spelling rules.

use wurda_alphabet::{
    Alphabet, AlphabetError, BasisKind, HitKind, Lexicon, LexiconHit, ReadRequest, RuneKey,
    WriteRequest,
};

const PAIRING: &str = "ang.futhorc";
const SCRIPT: &str = "anglo-frisian-futhorc";

struct KeyLexicon(Vec<(String, &'static str)>);

impl Lexicon for KeyLexicon {
    fn by_rune_key(&self, key: &RuneKey) -> Vec<LexiconHit> {
        self.0
            .iter()
            .filter(|(k, _)| k == key.as_str())
            .map(|(_, word)| LexiconHit {
                candidate: (*word).to_owned(),
                entry_id: format!("ang/{word}"),
                detail: None,
                kind: HitKind::Lemma,
                weight: 100,
            })
            .collect()
    }

    fn known(&self, _language: &str, _candidates: &[&str]) -> Vec<LexiconHit> {
        Vec::new()
    }
}

fn write(text: &str) -> (String, Vec<String>) {
    let out = Alphabet::builtin()
        .write(&WriteRequest::new(text, PAIRING))
        .unwrap_or_else(|e| panic!("{text}: {e}"));
    let alternatives = out.alternatives.iter().map(|a| a.text.clone()).collect();
    (out.text, alternatives)
}

#[test]
fn futhorc_is_listed_after_the_older_scripts_and_pairings() {
    let alpha = Alphabet::builtin();
    // The order that 0.3.0 had, with Old English and Old Frisian at the end: the first pairing of a language is
    // its default, and bare runes are read in the first script that has them all.
    let scripts: Vec<&str> = alpha.scripts().iter().map(|s| s.id.as_str()).collect();
    assert_eq!(
        scripts,
        [
            "elder-futhark",
            "gothic",
            "medieval-runes",
            "younger-futhark.long-branch",
            "younger-futhark.short-twig",
            "younger-futhark.staveless",
            SCRIPT,
        ]
    );
    let pairings: Vec<&str> = alpha.pairings().iter().map(|p| p.id.as_str()).collect();
    assert_eq!(
        pairings,
        [
            "gem-pro.elder-futhark",
            "got.elder-futhark",
            "got.gothic",
            "non.medieval-runes",
            "non.younger-futhark.long-branch",
            "non.younger-futhark.short-twig",
            "non.younger-futhark.staveless",
            PAIRING,
            "ofs.anglo-frisian-futhorc",
        ]
    );

    let script = alpha.scripts().iter().find(|s| s.id == SCRIPT).unwrap();
    assert_eq!(script.name, "Anglo-Saxon futhorc");
    assert_eq!(script.letters.len(), 31);
    assert_eq!(script.row_orders["standard"].len(), 31);
    assert_eq!(script.row_orders["thames"].len(), 28);
}

#[test]
fn writes_words_from_the_finds() {
    for (word, runes) in [
        ("fisċ", "ᚠᛁᛋᚳ"),
        ("Bēagnōþ", "ᛒᛠᚷᚾᚩᚦ"),
        ("dēad", "ᛞᛠᛞ"),
        ("þis", "ᚦᛁᛋ"),
        ("wōx", "ᚹᚩᚻᛋ"),
    ] {
        assert_eq!(write(word).0, runes, "{word}");
    }
}

#[test]
fn offers_the_other_spellings_of_the_finds() {
    for (word, main, other) in [
        ("hring", "ᚻᚱᛁᛝ", "ᚻᚱᛁᚾᚷ"),
        ("becun", "ᛒᛖᚳᚢᚾ", "ᛒᛖᛣᚢᚾ"),
        ("god", "ᚷᚩᛞ", "ᚸᚩᛞ"),
        ("ġeat", "ᚷᛠᛏ", "ᛡᛠᛏ"),
        ("worhte", "ᚹᚩᚱᚻᛏᛖ", "ᚹᚩᚱᛇᛏᛖ"),
        ("ēa", "ᛠ", "ᛖᚪ"),
    ] {
        let (text, alternatives) = write(word);
        assert_eq!(text, main, "{word}");
        assert!(
            alternatives.iter().any(|a| a == other),
            "{word}: {alternatives:?}"
        );
    }
}

#[test]
fn soft_g_inside_a_word_has_no_star_rune_alternative() {
    assert_eq!(write("dæġ"), ("ᛞᚫᚷ".to_owned(), Vec::new()));
}

#[test]
fn accepts_other_spellings_on_input() {
    for (typed, same) in [
        ("ƿulf", "wulf"),
        ("cweðan", "cweþan"),
        ("kyning", "cyning"),
        ("*FISĊ", "fisċ"),
        ("cȳþþu", "cyþþu"),
    ] {
        assert_eq!(write(typed).0, write(same).0, "{typed}");
    }
}

#[test]
fn transliteration_round_trips_and_accepts_runes_letters() {
    let alpha = Alphabet::builtin();
    let script = alpha.scripts().iter().find(|s| s.id == SCRIPT).unwrap();
    let row: String = script
        .letters
        .iter()
        .filter_map(|l| l.char.as_deref())
        .collect();
    let latin = alpha.transliterate(SCRIPT, &row).unwrap();
    assert_eq!(latin, "fuþorcgwhnijïpxstbemlŋœdaæyêakᴋḡ");
    assert_eq!(alpha.from_transliteration(SCRIPT, &latin).unwrap(), row);

    // The shapes ᚺ and ᛄ are read as ᚻ and ᛡ.
    assert_eq!(alpha.transliterate(SCRIPT, "ᚺᛄ").unwrap(), "hj");
    // Two runes ᛖᚪ stay apart from ᛠ.
    assert_eq!(alpha.transliterate(SCRIPT, "ᛖᚪᛠ").unwrap(), "eaêa");
    // Letters as RuneS writes them.
    assert_eq!(
        alpha
            .from_transliteration_lenient(SCRIPT, "be^agnoþᴊʜG")
            .unwrap(),
        "ᛒᛠᚷᚾᚩᚦᛡᛇᚸ"
    );
}

#[test]
fn every_spelling_of_a_word_leads_to_the_same_entry() {
    let alpha = Alphabet::builtin();
    let words = ["cyning", "gōd", "ġeat", "ælmihtiġ"];
    let lexicon = KeyLexicon(
        words
            .iter()
            .map(|w| {
                let keys = alpha.rune_keys(PAIRING, w).unwrap();
                assert!(
                    keys.iter()
                        .all(|k| k.as_str().starts_with("futhorc.old-english@1:"))
                );
                (keys[0].as_str().to_owned(), *w)
            })
            .collect(),
    );
    for (word, expected) in words.iter().zip(["ᚳᚣᚾᛁᛝ", "ᚷᚩᛞ", "ᚷᛠᛏ", "ᚫᛚᛗᛁᚻᛏᛁᚷ"])
    {
        let (main, alternatives) = write(word);
        assert_eq!(main, expected);
        let reading = alpha
            .read(&ReadRequest::new(&main, Some(PAIRING)), Some(&lexicon))
            .unwrap();
        assert_eq!(reading.words[0].candidates[0].text, *word);
        // Without a stored key, an alternative still gives the word as a possible reading.
        for alt in alternatives {
            let reading = alpha
                .read(
                    &ReadRequest {
                        runes: &alt,
                        pairing: Some(PAIRING),
                        max_candidates: 50,
                    },
                    None,
                )
                .unwrap();
            assert!(
                reading.words[0].candidates.iter().any(|c| c.text == *word),
                "{alt} does not give {word}"
            );
        }
    }
}

#[test]
fn basis_names_the_finds_and_unknown_letters_are_refused() {
    let alpha = Alphabet::builtin();
    let out = alpha.write(&WriteRequest::new("fisċ", PAIRING)).unwrap();
    assert_eq!(out.basis.kind, BasisKind::Inscriptions);
    assert!(out.basis.text.contains("Old English"));
    assert!(matches!(
        alpha.write(&WriteRequest::new("qu", PAIRING)),
        Err(AlphabetError::UnmappedInput { .. })
    ));
}

#[test]
fn bare_runes_keep_their_present_script() {
    let alpha = Alphabet::builtin();
    let elder = alpha.read(&ReadRequest::new("ᚺᛁᛚᛞᛁᛉ", None), None).unwrap();
    assert_eq!(elder.transliteration, "hildiz");
    let futhorc = alpha.read(&ReadRequest::new("ᛒᛠᚷᚾᚩᚦ", None), None).unwrap();
    assert_eq!(futhorc.transliteration, "bêagnoþ");
}
