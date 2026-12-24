//! Integration tests for Younger Futhark scripts, Old Norse spelling rules, and reading.

use std::collections::BTreeMap;

use wurda_alphabet::{
    Alphabet, BUILTIN_RULE_PACK, BasisKind, HitKind, Lexicon, LexiconHit, ReadRequest, RuneKey,
    Separator, WarningKind, WriteRequest,
};

struct MockOldNorseLexicon {
    known_words: BTreeMap<String, Vec<LexiconHit>>,
}

impl MockOldNorseLexicon {
    fn from_words(words: &[&str]) -> Self {
        let mut known_words: BTreeMap<String, Vec<LexiconHit>> = BTreeMap::new();
        for w in words {
            known_words
                .entry(w.to_lowercase())
                .or_default()
                .push(LexiconHit {
                    candidate: (*w).to_owned(),
                    entry_id: format!("non/{}", w.to_lowercase()),
                    detail: None,
                    kind: HitKind::Lemma,
                    weight: 100,
                });
        }
        Self { known_words }
    }
}

impl Lexicon for MockOldNorseLexicon {
    fn by_rune_key(&self, _key: &RuneKey) -> Vec<LexiconHit> {
        Vec::new()
    }

    fn known(&self, language: &str, candidates: &[&str]) -> Vec<LexiconHit> {
        if language != "non" {
            return Vec::new();
        }
        let mut out = Vec::new();
        for cand in candidates {
            if let Some(hits) = self.known_words.get(&cand.to_lowercase()) {
                out.extend(hits.iter().cloned());
            }
        }
        out
    }
}

#[test]
fn younger_futhark_scripts_preserve_elder_futhark_first_and_match_code_points() {
    let alpha = Alphabet::builtin();

    assert_eq!(alpha.scripts()[0].id, "elder-futhark");
    assert_eq!(alpha.pairings()[0].id, "gem-pro.elder-futhark");

    let lb = alpha
        .scripts()
        .iter()
        .find(|s| s.id == "younger-futhark.long-branch")
        .expect("long-branch script");
    assert_eq!(lb.name, "Younger Futhark, long-branch");
    assert_eq!(lb.font_note, None);
    let lb_row: String = lb
        .letters
        .iter()
        .filter_map(|l| l.char.as_deref())
        .collect();
    assert_eq!(lb_row, "ᚠᚢᚦᚬᚱᚴᚼᚾᛁᛅᛋᛏᛒᛘᛚᛦ");

    let st = alpha
        .scripts()
        .iter()
        .find(|s| s.id == "younger-futhark.short-twig")
        .expect("short-twig script");
    assert_eq!(st.name, "Younger Futhark, short-twig");
    assert_eq!(st.font_note, None);
    let st_row: String = st
        .letters
        .iter()
        .filter_map(|l| l.char.as_deref())
        .collect();
    assert_eq!(st_row, "ᚠᚢᚦᚭᚱᚴᚽᚿᛁᛆᛌᛐᛓᛙᛚᛧ");

    let sl = alpha
        .scripts()
        .iter()
        .find(|s| s.id == "younger-futhark.staveless")
        .expect("staveless script");
    assert_eq!(sl.name, "Younger Futhark, staveless (Hälsinge runes)");
    assert!(
        sl.font_note
            .as_deref()
            .is_some_and(|n| n.contains("BabelStone Runic Staveless") && n.contains("U+16D8"))
    );
    let sl_row: String = sl
        .letters
        .iter()
        .filter_map(|l| l.char.as_deref())
        .collect();
    // BabelStone Runic Staveless v. 3.002: m = U+16D8 (ᛘ), R = U+16E6 (ᛦ).
    assert_eq!(sl_row, "ᚠᚢᚦᚭᚱᚴᚽᚿᛁᛆᛌᛐᛓᛘᛚᛦ");

    // All three pairings report BasisKind::Inscriptions.
    for id in [
        "non.younger-futhark.long-branch",
        "non.younger-futhark.short-twig",
        "non.younger-futhark.staveless",
    ] {
        let p = alpha.pairings().iter().find(|p| p.id == id).unwrap();
        assert_eq!(p.basis.kind, BasisKind::Inscriptions);
    }

    assert!(!BUILTIN_RULE_PACK.is_empty());
}

#[test]
fn core_words_render_across_all_three_variants_with_expected_warnings_and_alternatives() {
    let alpha = Alphabet::builtin();

    let cases: &[(&str, &str, &str, &str, &str, bool)] = &[
        // (input, long-branch, short-twig, staveless, translit, expects_r_warning)
        ("konungʀ", "ᚴᚢᚾᚢᚴᛦ", "ᚴᚢᚿᚢᚴᛧ", "ᚴᚢᚿᚢᚴᛦ", "kunukR", false),
        ("Haraldr", "ᚼᛅᚱᛅᛚᛏᚱ", "ᚽᛆᚱᛆᛚᛐᚱ", "ᚽᛆᚱᛆᛚᛐᚱ", "haraltr", true),
        ("þegn", "ᚦᛁᚴᚾ", "ᚦᛁᚴᚿ", "ᚦᛁᚴᚿ", "þikn", false),
        ("skip", "ᛋᚴᛁᛒ", "ᛌᚴᛁᛓ", "ᛌᚴᛁᛓ", "skib", false),
        ("steinn", "ᛋᛏᛅᛁᚾ", "ᛌᛐᛆᛁᚿ", "ᛌᛐᛆᛁᚿ", "stain", false),
        ("rúnaʀ", "ᚱᚢᚾᛅᛦ", "ᚱᚢᚿᛆᛧ", "ᚱᚢᚿᛆᛦ", "runaR", false),
        ("austr", "ᛅᚢᛋᛏᚱ", "ᛆᚢᛌᛐᚱ", "ᛆᚢᛌᛐᚱ", "austr", true),
        ("ey", "ᛅᚢ", "ᛆᚢ", "ᛆᚢ", "au", false),
        ("ą", "ᚬ", "ᚭ", "ᚭ", "o", false),
        ("ǫnd", "ᚢᚾᛏ", "ᚢᚿᛐ", "ᚢᚿᛐ", "unt", false),
        ("önd", "ᚢᚾᛏ", "ᚢᚿᛐ", "ᚢᚿᛐ", "unt", false),
        ("x", "ᚴᛋ", "ᚴᛌ", "ᚴᛌ", "ks", false),
        ("z", "ᛏᛋ", "ᛐᛌ", "ᛐᛌ", "ts", false),
    ];

    for (input, exp_lb, exp_st, exp_sl, exp_tr, exp_r_warn) in cases {
        for (pairing, exp_runes, is_staveless) in [
            ("non.younger-futhark.long-branch", *exp_lb, false),
            ("non.younger-futhark.short-twig", *exp_st, false),
            ("non.younger-futhark.staveless", *exp_sl, true),
        ] {
            let res = alpha
                .write(&WriteRequest {
                    text: input,
                    pairing,
                    separator: Some(Separator::None),
                    direction: None,
                    max_alternatives: 16,
                    trace: true,
                })
                .unwrap_or_else(|e| panic!("write({input}, {pairing}): {e}"));
            assert_eq!(res.text, exp_runes, "{input} in {pairing}");
            assert_eq!(res.transliteration, *exp_tr, "{input} in {pairing}");
            assert_eq!(
                res.warnings.iter().any(
                    |w| w.kind == WarningKind::RuleNote && w.subject.as_deref() == Some("yf.r")
                ),
                *exp_r_warn,
                "r warning mismatch for {input} in {pairing}: {:?}",
                res.warnings
            );
            assert_eq!(
                res.warnings
                    .iter()
                    .any(|w| w.kind == WarningKind::FontRequired),
                is_staveless,
                "font warning mismatch for {input} in {pairing}"
            );
        }
    }

    // Check specific alternatives: steinn -> stin, konungʀ -> kununkR, rúnar -> RunAR, ǫnd -> ut.
    let steinn = alpha
        .write(&WriteRequest {
            text: "steinn",
            pairing: "non.younger-futhark.long-branch",
            separator: None,
            direction: None,
            max_alternatives: 16,
            trace: false,
        })
        .unwrap();
    assert!(
        steinn
            .alternatives
            .iter()
            .any(|a| a.transliteration == "stin")
    );

    let konungr = alpha
        .write(&WriteRequest {
            text: "konungʀ",
            pairing: "non.younger-futhark.long-branch",
            separator: None,
            direction: None,
            max_alternatives: 16,
            trace: false,
        })
        .unwrap();
    assert!(
        konungr
            .alternatives
            .iter()
            .any(|a| a.transliteration == "kununkR")
    );
    assert!(
        konungr
            .alternatives
            .iter()
            .any(|a| a.transliteration == "konukR")
    );

    let ond = alpha
        .write(&WriteRequest {
            text: "ǫnd",
            pairing: "non.younger-futhark.long-branch",
            separator: None,
            direction: None,
            max_alternatives: 16,
            trace: false,
        })
        .unwrap();
    assert!(ond.alternatives.iter().any(|a| a.transliteration == "ut"));

    let runar = alpha
        .write(&WriteRequest {
            text: "rúnar",
            pairing: "non.younger-futhark.long-branch",
            separator: None,
            direction: None,
            max_alternatives: 16,
            trace: false,
        })
        .unwrap();
    assert_eq!(runar.transliteration, "runar");
    assert!(
        runar
            .alternatives
            .iter()
            .any(|a| a.transliteration == "runaR")
    );
    // Warning must still fire even when trace = false.
    assert!(
        runar
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::RuleNote)
    );
}

#[test]
fn bare_read_prefers_short_twig_over_staveless_and_transliteration_round_trips() {
    let alpha = Alphabet::builtin();

    // Bare short-twig runes (skip = ᛌᚴᛁᛓ) are read as short-twig, with no FontRequired warning.
    let bare = alpha
        .read(&ReadRequest::new("ᛌᚴᛁᛓ", None), None)
        .expect("bare read");
    assert_eq!(bare.transliteration, "skib");
    assert!(
        bare.warnings
            .iter()
            .all(|w| w.kind != WarningKind::FontRequired),
        "bare runes matching short-twig must not emit staveless font warning"
    );

    // Explicit staveless pairing emits FontRequired on read as well.
    let sl_read = alpha
        .read(
            &ReadRequest::new("ᛌᚴᛁᛓ", Some("non.younger-futhark.staveless")),
            None,
        )
        .expect("staveless read");
    assert_eq!(sl_read.transliteration, "skib");
    assert!(
        sl_read
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::FontRequired)
    );

    // Strict and lenient transliteration round-trips across all three variants.
    for (script, row) in [
        ("younger-futhark.long-branch", "ᚠᚢᚦᚬᚱᚴᚼᚾᛁᛅᛋᛏᛒᛘᛚᛦ"),
        ("younger-futhark.short-twig", "ᚠᚢᚦᚭᚱᚴᚽᚿᛁᛆᛌᛐᛓᛙᛚᛧ"),
        ("younger-futhark.staveless", "ᚠᚢᚦᚭᚱᚴᚽᚿᛁᛆᛌᛐᛓᛘᛚᛦ"),
    ] {
        let tr = alpha.transliterate(script, row).unwrap();
        assert_eq!(tr, "fuþorkhniastbmlR", "{script}");
        assert_eq!(alpha.from_transliteration(script, &tr).unwrap(), row);
        assert_eq!(
            alpha
                .from_transliteration_lenient(script, "fuþąrkhniastbmlʀ")
                .unwrap(),
            row
        );
    }

    // Reader with mock Old Norse lexicon recovers core words.
    let lex = MockOldNorseLexicon::from_words(&["konungʀ", "haraldr", "þegn", "skip", "steinn"]);
    for (runes, expected) in [
        ("ᚴᚢᚾᚢᚴᛦ", "konungʀ"),
        ("ᚼᛅᚱᛅᛚᛏᚱ", "haraldr"),
        ("ᚦᛁᚴᚾ", "þegn"),
        ("ᛋᚴᛁᛒ", "skip"),
        ("ᛋᛏᛅᛁᚾ", "steinn"),
    ] {
        let reading = alpha
            .read(
                &ReadRequest {
                    runes,
                    pairing: Some("non.younger-futhark.long-branch"),
                    max_candidates: 50,
                },
                Some(&lex),
            )
            .unwrap();
        assert!(
            reading.words[0]
                .candidates
                .iter()
                .any(|c| c.text == expected),
            "reading {runes} missed {expected}; got {:?}",
            reading.words[0]
                .candidates
                .iter()
                .map(|c| c.text.as_str())
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn all_normalised_old_norse_vowels_and_consonants_segment_and_write() {
    let alpha = Alphabet::builtin();
    let inputs = [
        "áéíóúýæǽœøǿǫǫ́þðvjʀąą́",
        "Hróðmundr",
        "Guðnjótr",
        "Ásbjǫrn",
        "brœðr",
        "Eysteinn",
    ];
    for input in inputs {
        let res = alpha
            .write(&WriteRequest::new(input, "non.younger-futhark.long-branch"))
            .unwrap_or_else(|e| panic!("failed writing {input}: {e}"));
        assert!(!res.text.is_empty());
    }
}

#[test]
fn non_initial_r_fires_after_rewritten_neighbours_across_variants() {
    let alpha = Alphabet::builtin();
    let cases = [
        ("bjǫrn", "biurn", "biuRn"),
        ("agmundr", "akmuntr", "akmuntR"),
        ("auðbjǫrn", "auþbiurn", "auþbiuRn"),
        ("alfgeir", "alfkair", "alfkaiR"),
        ("arnbjǫrn", "arnbiurn", "aRnbiuRn"),
        ("auðgerðr", "auþkirþr", "auþkiRþR"),
    ];

    for pairing in [
        "non.younger-futhark.long-branch",
        "non.younger-futhark.short-twig",
        "non.younger-futhark.staveless",
    ] {
        for (input, expected_main, expected_yr_alt) in cases {
            let res = alpha
                .write(&WriteRequest {
                    text: input,
                    pairing,
                    separator: Some(Separator::None),
                    direction: None,
                    max_alternatives: 16,
                    trace: true,
                })
                .unwrap();
            assert_eq!(res.transliteration, expected_main, "{pairing} {input}");
            assert!(
                res.alternatives
                    .iter()
                    .any(|a| a.transliteration == expected_yr_alt),
                "{pairing} {input}: expected {expected_yr_alt} in {:?}",
                res.alternatives
                    .iter()
                    .map(|a| a.transliteration.as_str())
                    .collect::<Vec<_>>()
            );
            assert!(
                res.warnings.iter().any(
                    |w| w.kind == WarningKind::RuleNote && w.subject.as_deref() == Some("yf.r")
                ),
                "{pairing} {input}: expected RuleNote warning for yf.r"
            );
            assert!(
                res.trace.iter().any(|s| s.rule == "yf.r"),
                "{pairing} {input}: expected yf.r in trace"
            );
        }
    }

    // Long vowel followed by short vowel does not collapse as a consonant geminate.
    let vraa = alpha
        .write(&WriteRequest {
            text: "vráa",
            pairing: "non.younger-futhark.long-branch",
            separator: Some(Separator::None),
            direction: None,
            max_alternatives: 16,
            trace: false,
        })
        .unwrap();
    assert_eq!(vraa.transliteration, "uraa");
    assert!(
        vraa.alternatives
            .iter()
            .any(|a| a.transliteration == "uRaa")
    );
}
