//! Integration and property tests for SF-367: Reader, rune keys, and Lexicon ranking.

use std::collections::BTreeMap;

use proptest::prelude::*;
use unicode_normalization::UnicodeNormalization;
use wurda_alphabet::{
    Alphabet, AlphabetError, CandidateSource, HitKind, Lexicon, LexiconHit, ReadRequest, RuneKey,
    Span, WarningKind, WriteRequest,
};

#[derive(Default)]
struct MockLexicon {
    by_key: BTreeMap<String, Vec<LexiconHit>>,
    known_entries: BTreeMap<(String, String), Vec<LexiconHit>>,
}

impl MockLexicon {
    fn insert_rune_key(&mut self, key: &RuneKey, hit: LexiconHit) {
        self.by_key
            .entry(key.as_str().to_owned())
            .or_default()
            .push(hit);
    }

    fn insert_known(&mut self, language: &str, bare_text: &str, hit: LexiconHit) {
        self.known_entries
            .entry((language.to_owned(), bare_text.to_owned()))
            .or_default()
            .push(hit);
    }
}

impl Lexicon for MockLexicon {
    fn by_rune_key(&self, key: &RuneKey) -> Vec<LexiconHit> {
        self.by_key.get(key.as_str()).cloned().unwrap_or_default()
    }

    fn known(&self, language: &str, candidates: &[&str]) -> Vec<LexiconHit> {
        let mut out = Vec::new();
        for cand in candidates {
            let bare = cand.trim_start_matches('*');
            if let Some(hits) = self
                .known_entries
                .get(&(language.to_owned(), bare.to_owned()))
            {
                out.extend(hits.iter().cloned());
            }
        }
        out
    }
}

fn read_default(runes: &str, lexicon: Option<&dyn Lexicon>) -> wurda_alphabet::Reading {
    Alphabet::builtin()
        .read(
            &ReadRequest {
                runes,
                pairing: Some("gem-pro.elder-futhark"),
                max_candidates: 50,
            },
            lexicon,
        )
        .unwrap_or_else(|e| panic!("read failed for {runes:?}: {e}"))
}

#[test]
fn rune_keys_generate_main_and_alternative_keys() {
    let alpha = Alphabet::builtin();

    assert_eq!(
        alpha.rune_keys("gem-pro.elder-futhark", "*hildiz").unwrap(),
        vec![RuneKey::from_parts("elder-futhark.early", "1", "hildiz")]
    );

    let hundaz_keys = alpha.rune_keys("gem-pro.elder-futhark", "*hundaz").unwrap();
    assert_eq!(
        hundaz_keys,
        vec![
            RuneKey::from_parts("elder-futhark.early", "1", "hudaz"),
            RuneKey::from_parts("elder-futhark.early", "1", "hundaz"),
        ]
    );
    assert_eq!(hundaz_keys[0].orthography(), Some("elder-futhark.early"));
    assert_eq!(hundaz_keys[0].major(), Some("1"));
    assert_eq!(hundaz_keys[0].transliteration(), Some("hudaz"));
    assert_eq!(hundaz_keys[0].as_str(), "elder-futhark.early@1:hudaz");

    assert_eq!(
        alpha.rune_keys("gem-pro.elder-futhark", "*ingwaz").unwrap(),
        vec![
            RuneKey::from_parts("elder-futhark.early", "1", "iŋwaz"),
            RuneKey::from_parts("elder-futhark.early", "1", "ingwaz"),
        ]
    );

    assert_eq!(
        alpha.rune_keys("gem-pro.elder-futhark", "*hē₂r").unwrap(),
        vec![
            RuneKey::from_parts("elder-futhark.early", "1", "her"),
            RuneKey::from_parts("elder-futhark.early", "1", "hïr"),
        ]
    );
}

#[test]
fn lexicon_ranking_tiers_weights_and_ties_hold_deterministically() {
    let alpha = Alphabet::builtin();
    let mut lex = MockLexicon::default();

    let hildiz_key = RuneKey::from_parts("elder-futhark.early", "1", "hildiz");
    lex.insert_rune_key(
        &hildiz_key,
        LexiconHit {
            candidate: "*hildīz".to_owned(),
            entry_id: "hildiz-pl".to_owned(),
            detail: Some("nom.pl".to_owned()),
            kind: HitKind::Form,
            weight: 900,
        },
    );
    lex.insert_rune_key(
        &hildiz_key,
        LexiconHit {
            candidate: "*hildiz".to_owned(),
            entry_id: "hildiz-lem".to_owned(),
            detail: Some("battle".to_owned()),
            kind: HitKind::Lemma,
            weight: 100,
        },
    );
    lex.insert_rune_key(
        &hildiz_key,
        LexiconHit {
            candidate: "*hildiz-inscr".to_owned(),
            entry_id: "hildiz-inscr".to_owned(),
            detail: Some("inscription reading".to_owned()),
            kind: HitKind::InscriptionReading,
            weight: 1,
        },
    );
    lex.insert_known(
        "gem-pro",
        "hīldiz",
        LexiconHit {
            candidate: "*hīldiz".to_owned(),
            entry_id: "hildiz-alt".to_owned(),
            detail: None,
            kind: HitKind::Form,
            weight: 50,
        },
    );
    lex.insert_known(
        "gem-pro",
        "hilndiz",
        LexiconHit {
            candidate: "*hilndiz".to_owned(),
            entry_id: "hilndiz-known".to_owned(),
            detail: None,
            kind: HitKind::Lemma,
            weight: 200,
        },
    );

    let reading = read_default("ᚺᛁᛚᛞᛁᛉ", Some(&lex));
    assert_eq!(reading.transliteration, "hildiz");
    assert_eq!(reading.rule_pack_version, alpha.rule_pack_version());
    assert_eq!(
        reading.pairing.as_ref().map(|p| p.id.as_str()),
        Some("gem-pro.elder-futhark")
    );
    assert!(reading.warnings.is_empty());
    assert_eq!(reading.words.len(), 1);

    let w = &reading.words[0];
    assert_eq!(w.runes, "ᚺᛁᛚᛞᛁᛉ");
    assert_eq!(w.transliteration, "hildiz");
    assert_eq!(w.rune_key, "elder-futhark.early@1:hildiz");

    // InscriptionReading > Lemma > Form > Known (weight 200 > 50) > Unknown (fewer assumptions first)
    assert_eq!(
        w.candidates[0].source,
        CandidateSource::RuneKey(HitKind::InscriptionReading)
    );
    assert_eq!(w.candidates[0].text, "*hildiz-inscr");
    assert_eq!(
        w.candidates[1].source,
        CandidateSource::RuneKey(HitKind::Lemma)
    );
    assert_eq!(w.candidates[1].text, "*hildiz");
    assert_eq!(
        w.candidates[2].source,
        CandidateSource::RuneKey(HitKind::Form)
    );
    assert_eq!(w.candidates[2].text, "*hildīz");
    assert_eq!(w.candidates[2].assumptions, vec!["eld.length"]);
    assert_eq!(w.candidates[3].source, CandidateSource::Known);
    assert_eq!(w.candidates[3].text, "*hilndiz");
    assert_eq!(w.candidates[4].source, CandidateSource::Known);
    assert_eq!(w.candidates[4].text, "*hīldiz");
    assert!(w.candidates[4].score < w.candidates[3].score);
    assert_eq!(w.candidates[5].source, CandidateSource::Unknown);

    // Every pair is sorted strictly by score/rank tie-breakers.
    for pair in w.candidates.windows(2) {
        assert!(pair[0].score >= pair[1].score);
    }

    // Without a lexicon, all candidates are Unknown, ranked by fewer inverted rules then notation.
    let unranked = read_default("ᚺᛁᛚᛞᛁᛉ", None);
    let u = &unranked.words[0];
    assert_eq!(u.candidates[0].text, "hildiz");
    assert!(u.candidates[0].assumptions.is_empty());
    assert!(
        u.candidates
            .iter()
            .all(|c| c.source == CandidateSource::Unknown && c.entry_id.is_none())
    );
    assert!(u.candidates.iter().any(|c| c.text == "hildīz"));
}

#[test]
fn every_inverted_orthography_and_phonology_rule_recovers_source_word() {
    let cases = [
        ("ᚺᛁᛚᛞᛁᛉ", "hildiz"),
        ("ᛏᚨᚹᛁᛞᛟ", "tawidō"),
        ("ᛏᚨᚹᛁᛞᛟ", "tawidô"),
        ("ᛊᚹᛖᚱᛞᚨ", "swerdą"),
        ("ᛗᚨᚾᚨᛉ", "mannaz"),
        ("ᚲᚨᛏᚢᛉ", "kattuz"),
        ("ᚺᚢᛞᚨᛉ", "hundaz"),
        ("ᚹᛁᛏᚨᛞᚨᚺᛚᚨᛁᛒᚨᚾ", "witandahlaiban"),
        ("ᛁᛜᚹᚨᛉ", "ingwaz"),
        ("ᛁᚾᚷᚹᚨᛉ", "ingwaz"),
        ("ᛒᚨᛜᚲᛁᛉ", "bankiz"),
        ("ᛒᚱᚨᛜᚲᚨᛉ", "brannkaz"),
        ("ᛊᛁᛜᚹᚨᚾᚨ", "singwaną"),
        ("ᚺᚹᚨᛏ", "hwat"),
        ("ᚲᚹᛖᛗᚨᚾᚨ", "kwemaną"),
        ("ᚺᛚᚨᛁᛒᚨᛉ", "hlaibaz"),
        ("ᛗᛖᚲᛁᛃᚨᛉ", "mēkijaz"),
        ("ᚺᛖᚱ", "hē₂r"),
        ("ᚺᛇᚱ", "hē₂r"),
        ("ᚦᚢᚱᛁᛊᚨᛉ", "þurisaz"),
        ("ᚺᚨᚱᛃᚨ", "harja"),
        // Variant double-bar hagalaz maps through base letter to canonical rune key and source.
        ("ᚻᛁᛚᛞᛁᛉ", "hildiz"),
    ];

    for (runes, expected) in cases {
        let reading = read_default(runes, None);
        assert_eq!(reading.words.len(), 1);
        let cands = &reading.words[0].candidates;
        assert!(
            cands.iter().any(|c| c.text == expected),
            "expected {expected:?} among candidates for {runes:?}, got {:?}",
            cands.iter().map(|c| c.text.as_str()).collect::<Vec<_>>()
        );
    }

    // `ᚺᛇᚱ` emits both DisputedSoundValue and UnattestedInPeriod warnings.
    let eihwaz_read = read_default("ᚺᛇᚱ", None);
    assert!(
        eihwaz_read
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::DisputedSoundValue
                && w.subject.as_deref() == Some("elder.eihwaz"))
    );
    assert!(
        eihwaz_read
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::UnattestedInPeriod
                && w.subject.as_deref() == Some("elder.eihwaz"))
    );

    // Multi-word input separated by script dividers splits cleanly.
    let phrase = read_default("ᛖᚲ᛬ᚺᛚᛖᚹᚨᚷᚨᛊᛏᛁᛉ", None);
    assert_eq!(phrase.transliteration, "ek:hlewagastiz");
    assert_eq!(phrase.words.len(), 2);
    assert_eq!(phrase.words[0].transliteration, "ek");
    assert!(phrase.words[0].candidates.iter().any(|c| c.text == "ek"));
    assert_eq!(phrase.words[1].transliteration, "hlewagastiz");
    assert!(
        phrase.words[1]
            .candidates
            .iter()
            .any(|c| c.text == "hlewagastiz")
    );
}

#[test]
fn transliteration_only_mode_caps_and_errors_behave_per_spec() {
    let alpha = Alphabet::builtin();

    // `pairing: None` returns transliteration only (and script disputed warning if present).
    let tr_only = alpha
        .read(&ReadRequest::new("ᚺᛇᚱ᛬ᚺᚢᛞᚨᛉ", None), None)
        .unwrap();
    assert_eq!(tr_only.transliteration, "hïr:hudaz");
    assert!(tr_only.words.is_empty());
    assert!(tr_only.pairing.is_none());
    assert_eq!(tr_only.rule_pack_version, alpha.rule_pack_version());
    assert!(
        tr_only
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::DisputedSoundValue)
    );

    // `max_candidates` truncation sets `truncated = true`.
    let capped = alpha
        .read(
            &ReadRequest {
                runes: "ᚺᛁᛚᛞᛁᛉ",
                pairing: Some("gem-pro.elder-futhark"),
                max_candidates: 3,
            },
            None,
        )
        .unwrap();
    assert_eq!(capped.words[0].candidates.len(), 3);
    assert!(capped.words[0].truncated);

    // Expansion stops at 500 candidates per word and sets `truncated = true`.
    let long_word = read_default("ᚨᚨᚨᚨᚨᚨᚨᚨᚨᚨ", None);
    assert!(long_word.words[0].truncated);
    assert_eq!(long_word.words[0].candidates.len(), 50);

    // Limits & errors:
    assert_eq!(
        alpha
            .read(
                &ReadRequest::new("᛫ ᛬  ", Some("gem-pro.elder-futhark")),
                None
            )
            .unwrap_err(),
        AlphabetError::EmptyInput
    );
    assert_eq!(
        alpha
            .read(
                &ReadRequest {
                    runes: "ᚺ",
                    pairing: Some("gem-pro.elder-futhark"),
                    max_candidates: 51,
                },
                None
            )
            .unwrap_err(),
        AlphabetError::InputTooLong {
            field: "max_candidates".to_owned(),
            limit: 50,
        }
    );
    assert_eq!(
        alpha
            .read(
                &ReadRequest::new(&"ᚨ".repeat(65), Some("gem-pro.elder-futhark")),
                None
            )
            .unwrap_err(),
        AlphabetError::InputTooLong {
            field: "word".to_owned(),
            limit: 64,
        }
    );
    let seventeen_words = vec!["ᚨ"; 17].join(" ");
    assert_eq!(
        alpha
            .read(
                &ReadRequest::new(&seventeen_words, Some("gem-pro.elder-futhark")),
                None
            )
            .unwrap_err(),
        AlphabetError::InputTooLong {
            field: "words".to_owned(),
            limit: 16,
        }
    );
    assert_eq!(
        alpha
            .read(&ReadRequest::new("ᚺa", Some("gem-pro.elder-futhark")), None)
            .unwrap_err(),
        AlphabetError::UnknownCharacter {
            character: 'a',
            span: Span::new(3, 4),
        }
    );
    assert_eq!(
        alpha
            .read(
                &ReadRequest::new("ᚺ\t", Some("gem-pro.elder-futhark")),
                None
            )
            .unwrap_err(),
        AlphabetError::UnknownCharacter {
            character: '\t',
            span: Span::new(3, 4),
        }
    );
    assert_eq!(
        alpha
            .read(&ReadRequest::new("ᚺ", Some("missing.pairing")), None)
            .unwrap_err(),
        AlphabetError::UnknownPairing {
            id: "missing.pairing".to_owned(),
        }
    );
}

proptest! {
    #[test]
    fn reading_rendered_word_without_lexicon_recovers_source_spelling(
        onset in prop_oneof![
            Just(""), Just("h"), Just("f"), Just("þ"), Just("t"), Just("k"), Just("p"),
            Just("b"), Just("d"), Just("g"), Just("s"), Just("m"), Just("n"),
            Just("l"), Just("r"), Just("w"), Just("j"), Just("hw"), Just("kw"), Just("gw"),
        ],
        v1 in prop_oneof![Just("a"), Just("e"), Just("i"), Just("u"), Just("ai"), Just("au"), Just("eu"), Just("iu")],
        medial in prop_oneof![
            Just("nd"), Just("nt"), Just("mp"), Just("nk"),
            Just("tt"), Just("nn"), Just("ll"),
            Just("l"), Just("r"), Just("d"), Just("w"), Just("j"), Just("k"), Just("s"),
        ],
        v2 in prop_oneof![
            Just("a"), Just("ā"), Just("ą"), Just("i"), Just("ī"),
            Just("ō"), Just("ô"), Just("u"), Just("ū"),
        ],
        coda in prop_oneof![Just(""), Just("z"), Just("s"), Just("n"), Just("t")],
        use_nfd in any::<bool>(),
        with_asterisk in any::<bool>(),
    ) {
        let alpha = Alphabet::builtin();
        let canonical = format!("{onset}{v1}{medial}{v2}{coda}");
        let mut input = if use_nfd {
            canonical.nfd().collect::<String>()
        } else {
            canonical.clone()
        };
        if with_asterisk {
            input.insert(0, '*');
        }

        let rendered = alpha
            .write(&WriteRequest {
                text: &input,
                pairing: "gem-pro.elder-futhark",
                separator: None,
                direction: None,
                max_alternatives: 16,
                trace: false,
            })
            .unwrap();

        let reading1 = alpha
            .read(
                &ReadRequest {
                    runes: &rendered.text,
                    pairing: Some("gem-pro.elder-futhark"),
                    max_candidates: 50,
                },
                None,
            )
            .unwrap();
        let reading2 = alpha
            .read(
                &ReadRequest {
                    runes: &rendered.text,
                    pairing: Some("gem-pro.elder-futhark"),
                    max_candidates: 50,
                },
                None,
            )
            .unwrap();
        prop_assert_eq!(&reading1, &reading2);
        prop_assert_eq!(reading1.words.len(), 1);
        let cands = &reading1.words[0].candidates;
        prop_assert!(cands.len() <= 50, "candidates exceeded max_candidates");
        prop_assert!(
            cands.iter().any(|c| c.text == canonical),
            "reading {:?} (from {:?}) did not recover {:?}; top candidates: {:?}",
            rendered.text,
            input,
            canonical,
            cands.iter().take(15).map(|c| c.text.as_str()).collect::<Vec<_>>()
        );
    }

    #[test]
    fn reading_with_known_lexicon_recovers_multi_rule_words_across_500_expansion(
        onset in prop_oneof![Just(""), Just("h"), Just("s"), Just("k"), Just("g"), Just("hw"), Just("kw")],
        v1 in prop_oneof![Just("a"), Just("ā"), Just("ē"), Just("ē₂"), Just("i"), Just("ī"), Just("u"), Just("ū")],
        medial in prop_oneof![Just("nd"), Just("nt"), Just("nk"), Just("ngw"), Just("tt"), Just("nn"), Just("l"), Just("r")],
        v2 in prop_oneof![Just("a"), Just("ā"), Just("ą"), Just("i"), Just("ī"), Just("ō"), Just("ô"), Just("ǭ")],
        coda in prop_oneof![Just(""), Just("z"), Just("n")],
        with_asterisk in any::<bool>(),
    ) {
        let alpha = Alphabet::builtin();
        let canonical = format!("{onset}{v1}{medial}{v2}{coda}");
        let mut input = canonical.clone();
        if with_asterisk {
            input.insert(0, '*');
        }

        let mut lex = MockLexicon::default();
        lex.insert_known(
            "gem-pro",
            &canonical,
            LexiconHit {
                candidate: input.clone(),
                entry_id: "known-lemma".to_owned(),
                detail: None,
                kind: HitKind::Lemma,
                weight: 100,
            },
        );

        let rendered = alpha
            .write(&WriteRequest {
                text: &input,
                pairing: "gem-pro.elder-futhark",
                separator: None,
                direction: None,
                max_alternatives: 0,
                trace: false,
            })
            .unwrap();

        let reading = alpha
            .read(
                &ReadRequest {
                    runes: &rendered.text,
                    pairing: Some("gem-pro.elder-futhark"),
                    max_candidates: 20,
                },
                Some(&lex),
            )
            .unwrap();
        prop_assert_eq!(reading.words.len(), 1);
        let cands = &reading.words[0].candidates;
        prop_assert!(
            cands.iter().any(|c| c.text == input && c.source == CandidateSource::Known),
            "known lexicon reading {:?} did not rank {:?} from expansion; got {:?}",
            rendered.text,
            input,
            cands.iter().take(10).map(|c| c.text.as_str()).collect::<Vec<_>>()
        );
    }

    #[test]
    fn reading_any_rendered_word_with_rune_key_lexicon_returns_source_at_rank_one(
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
            1..=16
        ),
        with_asterisk in any::<bool>(),
    ) {
        let alpha = Alphabet::builtin();
        let canonical = units.concat();
        let mut input = canonical.clone();
        if with_asterisk {
            input.insert(0, '*');
        }

        let keys = alpha.rune_keys("gem-pro.elder-futhark", &input).unwrap();
        let mut lex = MockLexicon::default();
        for key in &keys {
            lex.insert_rune_key(
                key,
                LexiconHit {
                    candidate: input.clone(),
                    entry_id: "prop-lemma".to_owned(),
                    detail: None,
                    kind: HitKind::Lemma,
                    weight: 100,
                },
            );
        }

        let rendered = alpha
            .write(&WriteRequest {
                text: &input,
                pairing: "gem-pro.elder-futhark",
                separator: None,
                direction: None,
                max_alternatives: 16,
                trace: false,
            })
            .unwrap();

        // Check main rendering AND every alternative rendering against the reader.
        let mut all_renderings = vec![rendered.text.clone()];
        all_renderings.extend(rendered.alternatives.iter().map(|a| a.text.clone()));

        for runes in all_renderings {
            let reading = alpha
                .read(
                    &ReadRequest {
                        runes: &runes,
                        pairing: Some("gem-pro.elder-futhark"),
                        max_candidates: 20,
                    },
                    Some(&lex),
                )
                .unwrap();
            prop_assert_eq!(reading.words.len(), 1);
            let top = &reading.words[0].candidates[0];
            prop_assert_eq!(&top.text, &input);
            prop_assert_eq!(top.source, CandidateSource::RuneKey(HitKind::Lemma));
        }
    }
}
