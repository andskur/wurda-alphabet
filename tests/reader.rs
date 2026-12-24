//! Integration and property tests for Reader, rune keys, and Lexicon ranking.

use std::collections::BTreeMap;

use proptest::prelude::*;
use unicode_normalization::UnicodeNormalization;
use wurda_alphabet::{
    Alphabet, AlphabetError, CandidateSource, HitKind, Lexicon, LexiconHit, ReadRequest, RuneKey,
    Separator, Span, Stage, WarningKind, WriteRequest,
};

#[derive(Default)]
struct MockLexicon {
    by_key: BTreeMap<String, Vec<LexiconHit>>,
    known_entries: BTreeMap<String, BTreeMap<String, Vec<LexiconHit>>>,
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
            .entry(language.to_owned())
            .or_default()
            .entry(bare_text.nfc().collect())
            .or_default()
            .push(hit);
    }
}

impl Lexicon for MockLexicon {
    fn by_rune_key(&self, key: &RuneKey) -> Vec<LexiconHit> {
        self.by_key.get(key.as_str()).cloned().unwrap_or_default()
    }

    fn known(&self, language: &str, candidates: &[&str]) -> Vec<LexiconHit> {
        let Some(lang_map) = self.known_entries.get(language) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for cand in candidates {
            let trimmed = cand.trim_start_matches('*');
            if trimmed.is_ascii() || unicode_normalization::is_nfc(trimmed) {
                if let Some(hits) = lang_map.get(trimmed) {
                    out.extend(hits.iter().cloned());
                }
            } else {
                let bare: String = trimmed.nfc().collect();
                if let Some(hits) = lang_map.get(&bare) {
                    out.extend(hits.iter().cloned());
                }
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

fn candidate_writes_back(alpha: &Alphabet, candidate: &str, canonical_runes: &str) -> bool {
    let Ok(r0) = alpha.write(&WriteRequest {
        text: candidate,
        pairing: "gem-pro.elder-futhark",
        separator: Some(Separator::None),
        direction: None,
        max_alternatives: 0,
        trace: false,
    }) else {
        return false;
    };
    if r0.text == canonical_runes {
        return true;
    }
    let Ok(rendered) = alpha.write(&WriteRequest {
        text: candidate,
        pairing: "gem-pro.elder-futhark",
        separator: Some(Separator::None),
        direction: None,
        max_alternatives: 16,
        trace: false,
    }) else {
        return false;
    };
    rendered
        .alternatives
        .iter()
        .any(|alt| alt.text == canonical_runes)
}

#[test]
fn rune_keys_generate_per_word_main_and_alternative_keys() {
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

    // Multi-word input produces one rune key per word (matching `read` lookups).
    assert_eq!(
        alpha
            .rune_keys("gem-pro.elder-futhark", "ek hlewagastiz")
            .unwrap(),
        vec![
            RuneKey::from_parts("elder-futhark.early", "1", "ek"),
            RuneKey::from_parts("elder-futhark.early", "1", "hlewagastiz"),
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
    // Dictionary answers with NFD / uppercase `*` forms map back cleanly and normalise without `*`.
    lex.insert_known(
        "gem-pro",
        "hīldiz",
        LexiconHit {
            candidate: "*hi\u{0304}ldiz".to_owned(),
            entry_id: "hildiz-alt".to_owned(),
            detail: None,
            kind: HitKind::Form,
            weight: 50,
        },
    );
    lex.insert_known(
        "gem-pro",
        "hįldiz",
        LexiconHit {
            candidate: "*HĮLDIZ".to_owned(),
            entry_id: "hildiz-nasal-known".to_owned(),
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

    // InscriptionReading > Lemma > Form > Known (weight 200 > 50) > Unknown.
    // All Candidate.text values strip leading `*` and normalise to NFC.
    assert_eq!(
        w.candidates[0].source,
        CandidateSource::RuneKey(HitKind::InscriptionReading)
    );
    assert_eq!(w.candidates[0].text, "hildiz-inscr");
    assert_eq!(
        w.candidates[1].source,
        CandidateSource::RuneKey(HitKind::Lemma)
    );
    assert_eq!(w.candidates[1].text, "hildiz");
    assert_eq!(
        w.candidates[2].source,
        CandidateSource::RuneKey(HitKind::Form)
    );
    assert_eq!(w.candidates[2].text, "hildīz");
    assert_eq!(w.candidates[2].assumptions, vec!["eld.length"]);
    assert_eq!(w.candidates[3].source, CandidateSource::Known);
    assert_eq!(w.candidates[3].text, "HĮLDIZ");
    assert_eq!(w.candidates[4].source, CandidateSource::Known);
    assert_eq!(w.candidates[4].text, "hīldiz");
    assert!(w.candidates[4].score < w.candidates[3].score);
    assert_eq!(w.candidates[5].source, CandidateSource::Unknown);

    // Within Unknown, prior (cost) strictly orders before notation.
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

    // Weight beats prior inside the Known tier even if one candidate has more assumptions.
    let mut weight_lex = MockLexicon::default();
    weight_lex.insert_known(
        "gem-pro",
        "hildiz",
        LexiconHit {
            candidate: "hildiz".to_owned(),
            entry_id: "low-w".to_owned(),
            detail: None,
            kind: HitKind::Lemma,
            weight: 10,
        },
    );
    weight_lex.insert_known(
        "gem-pro",
        "hįldīz",
        LexiconHit {
            candidate: "hįldīz".to_owned(),
            entry_id: "high-w".to_owned(),
            detail: None,
            kind: HitKind::Lemma,
            weight: 500,
        },
    );
    let weight_read = read_default("ᚺᛁᛚᛞᛁᛉ", Some(&weight_lex));
    assert_eq!(weight_read.words[0].candidates[0].text, "hįldīz");
    assert_eq!(weight_read.words[0].candidates[1].text, "hildiz");
}

#[test]
fn every_inverted_orthography_and_phonology_rule_recovers_source_word_and_sounds_clean() {
    let alpha = Alphabet::builtin();
    let cases = [
        ("ᚺᛁᛚᛞᛁᛉ", "hildiz"),
        ("ᛏᚨᚹᛁᛞᛟ", "tawidō"),
        ("ᛏᚨᚹᛁᛞᛟ", "tawidô"),
        ("ᛊᚹᛖᚱᛞᚨ", "swerdą"),
        ("ᛗᚨᚾᚨᛉ", "mannaz"),
        ("ᚲᚨᛏᚢᛉ", "kattuz"),
        ("ᚺᚢᛞᚨᛉ", "hundaz"),
        ("ᚹᛁᛏᚨᛞᚨᚺᛚᚨᛁᛒᚨᚾ", "witandahlaiban"),
        ("ᚹᛁᛏᚨᛞᚨᚺᛚᚨᛁᛒᚨᚾᚨ", "witandahlaibana"),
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
        ("ᛚᛁᚲᚱᚨᛉ", "likkraz"),
        ("ᚠᚢᛚᚾᚨᚾᚨ", "fullnaną"),
        ("ᚲᚱᚨᛒᛚᛟᚾᚨ", "krabblōną"),
        ("ᛊᚨᛞᚨᛉ", "samdaz"),
        ("ᚲᛚᚢᚲᚲᚹᛟᚾ", "klukkwōn"),
        ("ᚦᛁᚲᚲᚹᛟᚾ", "þikkwōn"),
        ("ᚹᛏᛏᛖᛏ", "wtntet"),
        ("ᚨᛚᛚᚨ", "al+la"),
        ("ᚨᚾᚾᚨ", "an+na"),
        ("ᚨᛗᛗᚨ", "am+ma"),
        ("ᚾᚾᚨᛁ", "n+nai"),
        // Variant double-bar hagalaz maps through base letter to canonical rune key and source.
        ("ᚻᛁᛚᛞᛁᛉ", "hildiz"),
    ];

    for (runes, expected) in cases {
        let reading = read_default(runes, None);
        assert_eq!(reading.words.len(), 1);
        let cands = &reading.words[0].candidates;
        let canonical_runes: String = runes
            .chars()
            .map(|c| if c == 'ᚻ' { 'ᚺ' } else { c })
            .collect();
        for cand in cands {
            assert!(
                candidate_writes_back(alpha, &cand.text, &canonical_runes),
                "candidate {:?} (for {runes:?}) failed write-back soundness check",
                cand.text
            );
        }
        assert!(
            cands.iter().any(|c| c.text == expected),
            "expected {expected:?} among candidates for {runes:?}, got {:?}",
            cands.iter().map(|c| c.text.as_str()).collect::<Vec<_>>()
        );
    }

    // `*wītandahlaibaną` also matches cleanly via `known` (with no `by_rune_key` hit).
    let mut lex = MockLexicon::default();
    lex.insert_known(
        "gem-pro",
        "wītandahlaibaną",
        LexiconHit {
            candidate: "*wītandahlaibaną".to_owned(),
            entry_id: "witandahlaibana".to_owned(),
            detail: None,
            kind: HitKind::Lemma,
            weight: 100,
        },
    );
    let wit_known = read_default("ᚹᛁᛏᚨᛞᚨᚺᛚᚨᛁᛒᚨᚾᚨ", Some(&lex));
    assert_eq!(wit_known.words[0].candidates[0].text, "wītandahlaibaną");
    assert_eq!(
        wit_known.words[0].candidates[0].source,
        CandidateSource::Known
    );
    let wit_all = alpha
        .read(
            &ReadRequest {
                runes: "ᚹᛁᛏᚨᛞᚨᚺᛚᚨᛁᛒᚨᚾᚨ",
                pairing: Some("gem-pro.elder-futhark"),
                max_candidates: 50,
            },
            Some(&lex),
        )
        .unwrap();
    assert!(
        wit_all.words[0]
            .candidates
            .iter()
            .all(|c| candidate_writes_back(alpha, &c.text, "ᚹᛁᛏᚨᛞᚨᚺᛚᚨᛁᛒᚨᚾᚨ"))
    );

    // Whole-word mode consistency: reading `ᚹᛁᛏᚨᚾᛞᚨᚺᛚᚨᛁᛒᚨᚾ` (nasal written) never mixes
    // `eld.nasal-stop` omitted-nasal insertion elsewhere (`witandahlaimban`), and every
    // candidate writes back.
    let wit_written = read_default("ᚹᛁᛏᚨᚾᛞᚨᚺᛚᚨᛁᛒᚨᚾ", None);
    assert!(
        wit_written.words[0]
            .candidates
            .iter()
            .all(|c| !c.text.contains("mb")
                && candidate_writes_back(alpha, &c.text, "ᚹᛁᛏᚨᚾᛞᚨᚺᛚᚨᛁᛒᚨᚾ"))
    );

    // `ᛖᚺᛇᚱ` locks `eld.e2-eihwaz` for the whole word so `ᛖ` is not simultaneously read as `ē₂`.
    let mixed_e2 = read_default("ᛖᚺᛇᚱ", None);
    assert!(
        mixed_e2.words[0]
            .candidates
            .iter()
            .all(|c| candidate_writes_back(alpha, &c.text, "ᛖᚺᛇᚱ"))
    );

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

    lex.insert_known(
        "gem-pro",
        "gudawabjją",
        LexiconHit {
            candidate: "*gudawabjją".to_owned(),
            entry_id: "gudawabjja".to_owned(),
            detail: None,
            kind: HitKind::Lemma,
            weight: 100,
        },
    );
    let guda_known = read_default("ᚷᚢᛞᚨᚹᚨᛒᛃᚨ", Some(&lex));
    assert_eq!(guda_known.words[0].candidates[0].text, "gudawabjją");
    assert_eq!(
        guda_known.words[0].candidates[0].source,
        CandidateSource::Known
    );

    // Homorganic nasal restoration (`sandaz`) outranks heterorganic (`samdaz`) at equal weight.
    let sadaz = read_default("ᛊᚨᛞᚨᛉ", None);
    let sandaz_pos = sadaz.words[0]
        .candidates
        .iter()
        .position(|c| c.text == "sandaz")
        .expect("sandaz present");
    let samdaz_pos = sadaz.words[0]
        .candidates
        .iter()
        .position(|c| c.text == "samdaz")
        .expect("samdaz present");
    assert!(sandaz_pos < samdaz_pos);

    // `ᛇᛏᚲᚾᚷᚾᛒᛁᛒ` cannot recover `*ē₂tkngnbib` (3 toggles exceed `<= 2`), so every returned
    // candidate must write back; however, default-mode `nasal + dropped nasal + stop` forms
    // (`ē₂tkngnmbib` -> `ᛇᛏᚲᚾᚷᚾᛒᛁᛒ`, `anmba` -> `ᚨᚾᛒᚨ`) and `+` boundaries (`ē₂nmgm+k` -> `ᛇᚾᚷᛗᚲ`)
    // remain reachable within the `<= 2` toggle bound.
    let mut three_lex = MockLexicon::default();
    three_lex.insert_known(
        "gem-pro",
        "ē₂tkngnbib",
        LexiconHit {
            candidate: "*ē₂tkngnbib".to_owned(),
            entry_id: "three-toggle".to_owned(),
            detail: None,
            kind: HitKind::Lemma,
            weight: 100,
        },
    );
    let three_read = read_default("ᛇᛏᚲᚾᚷᚾᛒᛁᛒ", Some(&three_lex));
    assert!(
        three_read.words[0]
            .candidates
            .iter()
            .all(|c| c.text != "ē₂tkngnbib" && candidate_writes_back(alpha, &c.text, "ᛇᛏᚲᚾᚷᚾᛒᛁᛒ"))
    );

    for (word, target_runes) in [
        ("anmba", "ᚨᚾᛒᚨ"),
        ("ē₂tkngnmbib", "ᛇᛏᚲᚾᚷᚾᛒᛁᛒ"),
        ("ē₂nmgm+k", "ᛇᚾᚷᛗᚲ"),
    ] {
        let rendered = alpha
            .write(&WriteRequest {
                text: word,
                pairing: "gem-pro.elder-futhark",
                separator: Some(Separator::None),
                direction: None,
                max_alternatives: 16,
                trace: false,
            })
            .unwrap();
        let mut forms = vec![rendered.text];
        forms.extend(rendered.alternatives.into_iter().map(|a| a.text));
        assert!(
            forms.iter().any(|f| f == target_runes),
            "expected {word:?} to write {target_runes:?}, got {forms:?}"
        );
        let mut lex = MockLexicon::default();
        lex.insert_known(
            "gem-pro",
            word,
            LexiconHit {
                candidate: format!("*{word}"),
                entry_id: word.to_owned(),
                detail: None,
                kind: HitKind::Lemma,
                weight: 100,
            },
        );
        let r = read_default(target_runes, Some(&lex));
        assert!(
            r.words[0]
                .candidates
                .iter()
                .any(|c| c.text == word && candidate_writes_back(alpha, &c.text, target_runes)),
            "expected {word:?} when reading {target_runes:?}, got {:?}",
            r.words[0]
                .candidates
                .iter()
                .map(|c| c.text.as_str())
                .collect::<Vec<_>>()
        );
    }

    // `mk` -> `ᛗᚲ` and `mgw` -> `ᛗᚷᚹ` (`eld.nasal-stop-written` with `m` before velar stops) and
    // `hkwkwkwggw` -> `ᚺᚲᚹᚲᚹᚷᚷᚹ` (`kwkw` + `kw` + `g` + `gw`) must all recover the source spelling.
    for (word, target_runes) in [("mk", "ᛗᚲ"), ("mgw", "ᛗᚷᚹ"), ("hkwkwkwggw", "ᚺᚲᚹᚲᚹᚷᚷᚹ")]
    {
        let rendered = alpha
            .write(&WriteRequest {
                text: word,
                pairing: "gem-pro.elder-futhark",
                separator: Some(Separator::None),
                direction: None,
                max_alternatives: 16,
                trace: false,
            })
            .unwrap();
        let mut forms = vec![rendered.text];
        forms.extend(rendered.alternatives.into_iter().map(|a| a.text));
        assert!(
            forms.iter().any(|f| f == target_runes),
            "expected {word:?} to write {target_runes:?}, got {forms:?}"
        );
        for runes in forms {
            let reading = read_default(&runes, None);
            assert_eq!(reading.words.len(), 1);
            let w = &reading.words[0];
            assert!(
                !w.candidates.is_empty(),
                "word {word:?} -> {runes:?} returned 0 candidates (truncated={})",
                w.truncated
            );
            if runes == target_runes {
                assert!(
                    w.candidates.iter().any(|c| c.text == word),
                    "expected {word:?} in candidates for {target_runes:?}, got {:?}",
                    w.candidates
                        .iter()
                        .map(|c| c.text.as_str())
                        .collect::<Vec<_>>()
                );
            }
        }
    }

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

    // Limits & errors: `max_candidates` must be in `1..=50`.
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
                    max_candidates: 0,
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
            .read(
                &ReadRequest::new(&"ᚨ".repeat(1089), Some("gem-pro.elder-futhark")),
                None
            )
            .unwrap_err(),
        AlphabetError::InputTooLong {
            field: "runes".to_owned(),
            limit: 1088,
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

#[test]
fn unexpanded_known_hits_are_capped_and_scored_without_prior_zero_advantage() {
    struct ExtraHitLexicon;
    impl Lexicon for ExtraHitLexicon {
        fn by_rune_key(&self, _key: &RuneKey) -> Vec<LexiconHit> {
            Vec::new()
        }

        fn known(&self, _language: &str, _candidates: &[&str]) -> Vec<LexiconHit> {
            // Return one valid expanded prior-0 form (`witandahlaibana`), one valid unexpanded
            // multi-rule form (`wīttāndahlaibannā`), plus 80 extra unexpanded variants to exercise
            // the 64-hit cap and computed non-zero prior.
            let mut hits = vec![
                LexiconHit {
                    candidate: "*witandahlaibana".to_owned(),
                    entry_id: "exp-0".to_owned(),
                    detail: None,
                    kind: HitKind::Lemma,
                    weight: 100,
                },
                LexiconHit {
                    candidate: "*wīttāndahlaibannā".to_owned(),
                    entry_id: "unexp-high-prior".to_owned(),
                    detail: None,
                    kind: HitKind::Lemma,
                    weight: 100,
                },
            ];
            let vowels_a = ["a", "ā"];
            for i in 0..80 {
                let v = vowels_a[i % 2];
                let t = if i / 2 % 2 == 0 { "tt" } else { "t" };
                let l = if i / 4 % 2 == 0 { "ll" } else { "l" };
                let b = if i / 8 % 2 == 0 { "bb" } else { "b" };
                let n = if i / 16 % 2 == 0 { "nn" } else { "n" };
                let end = if i / 32 % 2 == 0 { "a" } else { "ā" };
                let form = format!("wī{t}{v}ndah{l}ai{b}a{n}{end}");
                // Place a high-weight hit past index 64 so sorting by weight before capping keeps it.
                let w = if i == 75 { 95 } else { 90 };
                hits.push(LexiconHit {
                    candidate: form,
                    entry_id: format!("extra-{i}"),
                    detail: None,
                    kind: HitKind::Form,
                    weight: w,
                });
            }
            hits
        }
    }

    let reading = read_default("ᚹᛁᛏᚨᚾᛞᚨᚺᛚᚨᛁᛒᚨᚾᚨ", Some(&ExtraHitLexicon));
    assert!(reading.words[0].truncated);
    let cands = &reading.words[0].candidates;
    assert_eq!(cands[0].text, "witandahlaibana");
    let unexp = cands
        .iter()
        .find(|c| c.text == "wīttāndahlaibannā")
        .expect("unexpanded hit recovered");
    assert!(unexp.score < cands[0].score);
    assert!(!unexp.assumptions.is_empty());
    // High-weight (200) hit at unsorted index 75 must survive the 64-hit cap ahead of weight 90.
    assert!(
        cands
            .iter()
            .any(|c| c.entry_id.as_deref() == Some("extra-75")),
        "weight-200 unexpanded hit past index 64 should survive sorting before capping"
    );
}

#[cfg(feature = "authoring")]
#[test]
fn profile_without_always_geminate_rule_reads_adjacent_identical_consonants() {
    use wurda_alphabet::authoring::{AuthoringInputs, compile_rule_pack_from_inputs};

    let mut phon_no_gem = include_str!("../data/phonology/gem-pro.wiktionary.toml").to_owned();
    if let Some(pos) = phon_no_gem.find("[[rule]]\nid = \"gem.gemination\"") {
        phon_no_gem.truncate(pos);
    }
    let ortho_raw = include_str!("../data/orthography/elder-futhark.early.toml");
    let (head, tail) = ortho_raw.split_once("id = \"eld.geminate\"").unwrap();
    let ortho_no_gem = format!(
        "{head}id = \"eld.geminate\"{}",
        tail.replacen("mode = \"always\"", "mode = \"variant\"", 1)
    );
    assert_ne!(ortho_no_gem, ortho_raw);
    let inputs = AuthoringInputs {
        sources: ("sources.toml", include_str!("../data/sources.toml")),
        basis: ("basis.toml", include_str!("../data/basis.toml")),
        sounds: ("sounds.toml", include_str!("../data/sounds.toml")),
        scripts: &[(
            "scripts/elder-futhark.toml",
            include_str!("../data/scripts/elder-futhark.toml"),
        )],
        phonology: &[("phonology/gem-pro.wiktionary.toml", &phon_no_gem)],
        orthography: &[("orthography/elder-futhark.early.toml", &ortho_no_gem)],
        transliteration: &[(
            "translit/elder-futhark.standard.toml",
            include_str!("../data/translit/elder-futhark.standard.toml"),
        )],
        pairings: (
            "pairings.toml",
            r#"
format_version = 1
[[pairing]]
id = "gem-pro.elder-futhark"
phonology = "gem-pro.wiktionary"
orthography = "elder-futhark.early"
transliteration = "elder-futhark.standard"
basis = { kind = "convention", text_id = "basis.gem-pro.elder-futhark" }
defaults = { separator = "none", direction = "ltr", max_alternatives = 4 }
"#,
        ),
    };
    let bytes = compile_rule_pack_from_inputs("2026.12.5", &inputs).unwrap();
    let custom = Alphabet::from_rule_pack(&bytes).unwrap();
    let reading = custom
        .read(
            &ReadRequest::new("ᚨᛚᛚᚨ", Some("gem-pro.elder-futhark")),
            None,
        )
        .unwrap();
    assert!(
        reading.words[0].candidates.iter().any(|c| c.text == "alla"),
        "expected 'alla' without always-on geminate rule, got {:?}",
        reading.words[0]
            .candidates
            .iter()
            .map(|c| c.text.as_str())
            .collect::<Vec<_>>()
    );
}

#[test]
fn maximal_input_bounds_work_and_marks_truncated() {
    struct EmptyLexicon;
    impl Lexicon for EmptyLexicon {
        fn by_rune_key(&self, _key: &RuneKey) -> Vec<LexiconHit> {
            Vec::new()
        }

        fn known(&self, _language: &str, _candidates: &[&str]) -> Vec<LexiconHit> {
            Vec::new()
        }
    }

    struct EchoAllLexicon;
    impl Lexicon for EchoAllLexicon {
        fn by_rune_key(&self, _key: &RuneKey) -> Vec<LexiconHit> {
            Vec::new()
        }

        fn known(&self, _language: &str, candidates: &[&str]) -> Vec<LexiconHit> {
            candidates
                .iter()
                .enumerate()
                .map(|(i, c)| LexiconHit {
                    candidate: (*c).to_owned(),
                    entry_id: format!("echo-{i}"),
                    detail: None,
                    kind: HitKind::Lemma,
                    weight: 100,
                })
                .collect()
        }
    }

    let alpha = Alphabet::builtin();
    let mut pop_lex = MockLexicon::default();
    pop_lex.insert_known(
        "gem-pro",
        "handubano",
        LexiconHit {
            candidate: "*handubano".to_owned(),
            entry_id: "handubano".to_owned(),
            detail: None,
            kind: HitKind::Lemma,
            weight: 100,
        },
    );

    let t_8_none = std::time::Instant::now();
    let _ = read_default("ᚺᚨᚾᛞᚢᛒᚨᚾᛟ", None);
    let elapsed_8_none = t_8_none.elapsed();

    let t_8_empty = std::time::Instant::now();
    let _ = read_default("ᚺᚨᚾᛞᚢᛒᚨᚾᛟ", Some(&EmptyLexicon));
    let elapsed_8_empty = t_8_empty.elapsed();

    let t_8_pop = std::time::Instant::now();
    let _ = read_default("ᚺᚨᚾᛞᚢᛒᚨᚾᛟ", Some(&pop_lex));
    let elapsed_8_pop = t_8_pop.elapsed();

    let t_8_echo = std::time::Instant::now();
    let _ = read_default("ᚺᚨᚾᛞᚢᛒᚨᚾᛟ", Some(&EchoAllLexicon));
    let elapsed_8_echo = t_8_echo.elapsed();

    let t_al = std::time::Instant::now();
    let _ = read_default("ᚨᛚᚨᛗᚨᚾᛁᛉ", Some(&EmptyLexicon));
    let elapsed_al = t_al.elapsed();

    let max_word = "ᚺᚨᚾᛞᚢᛒᚨᚾ".repeat(8); // 64 runes
    let t_64 = std::time::Instant::now();
    let single = alpha
        .read(
            &ReadRequest::new(&max_word, Some("gem-pro.elder-futhark")),
            Some(&EmptyLexicon),
        )
        .unwrap();
    let elapsed_64 = t_64.elapsed();
    assert_eq!(single.words.len(), 1);
    assert!(single.words[0].truncated);

    let max_input = vec![max_word.as_str(); 16].join(" ");
    let t_max = std::time::Instant::now();
    let reading = alpha
        .read(
            &ReadRequest::new(&max_input, Some("gem-pro.elder-futhark")),
            Some(&EmptyLexicon),
        )
        .unwrap();
    let elapsed_max = t_max.elapsed();

    let t_max_echo = std::time::Instant::now();
    let echo_max = alpha
        .read(
            &ReadRequest::new(&max_input, Some("gem-pro.elder-futhark")),
            Some(&EchoAllLexicon),
        )
        .unwrap();
    let elapsed_max_echo = t_max_echo.elapsed();
    assert_eq!(echo_max.words.len(), 16);
    assert!(echo_max.words.iter().all(|w| w.truncated));

    // When write checks run out without finding candidates, `None` and `EmptyLexicon` must agree
    // on `truncated = true` (`ᛜᚷᛖᛖᛖᛈᛊ` from `ngmgē₂eēps`).
    let ngmg_none = read_default("ᛜᚷᛖᛖᛖᛈᛊ", None);
    let ngmg_empty = read_default("ᛜᚷᛖᛖᛖᛈᛊ", Some(&EmptyLexicon));
    assert_eq!(
        ngmg_none.words[0].candidates,
        ngmg_empty.words[0].candidates
    );
    assert!(ngmg_none.words[0].truncated);
    assert!(ngmg_empty.words[0].truncated);

    eprintln!(
        "reader timings: 8none={elapsed_8_none:?} 8empty={elapsed_8_empty:?} 8pop={elapsed_8_pop:?} 8echo={elapsed_8_echo:?} alamaniz={elapsed_al:?} 64r={elapsed_64:?} 16x64r={elapsed_max:?} 16x64echo={elapsed_max_echo:?}"
    );
    assert_eq!(reading.words.len(), 16);
    assert!(
        reading
            .words
            .iter()
            .all(|w| w.truncated && !w.candidates.is_empty())
    );
}

#[test]
#[ignore = "requires local WURDA_EXTRACT_PATH jsonl extract"]
fn real_extract_lemmas_round_trip_through_reader() {
    let path = std::env::var("WURDA_EXTRACT_PATH")
        .expect("set WURDA_EXTRACT_PATH to run extract completeness test");
    let content = std::fs::read_to_string(&path).expect("read extract file");
    let alpha = Alphabet::builtin();

    let mut total_tested = 0usize;
    let mut skipped_non_word = 0usize;
    let mut missed = Vec::new();

    for line in content.lines() {
        let rest = if let Some(pos) = line.find("\"word\": \"") {
            &line[pos + 9..]
        } else if let Some(pos) = line.find("\"word\":\"") {
            &line[pos + 8..]
        } else {
            continue;
        };
        let Some(end) = rest.find('"') else {
            continue;
        };
        let raw_word = &rest[..end];
        if raw_word.is_empty()
            || raw_word.contains(' ')
            || raw_word.contains('(')
            || raw_word.contains(')')
        {
            skipped_non_word += 1;
            continue;
        }
        let Ok(rendered) = alpha.write(&WriteRequest {
            text: raw_word,
            pairing: "gem-pro.elder-futhark",
            separator: Some(Separator::None),
            direction: None,
            max_alternatives: 16,
            trace: true,
        }) else {
            skipped_non_word += 1;
            continue;
        };
        let expected_norm = rendered
            .trace
            .iter()
            .find(|s| s.stage == Stage::Segment)
            .map(|s| s.before.clone())
            .unwrap_or_else(|| raw_word.nfc().collect::<String>());
        let mut lex = MockLexicon::default();
        lex.insert_known(
            "gem-pro",
            &expected_norm,
            LexiconHit {
                candidate: expected_norm.clone(),
                entry_id: "extract".to_owned(),
                detail: None,
                kind: HitKind::Lemma,
                weight: 100,
            },
        );
        let mut forms = vec![rendered.text];
        forms.extend(rendered.alternatives.into_iter().map(|a| a.text));
        for form_runes in forms {
            total_tested += 1;
            let reading = read_default(&form_runes, Some(&lex));
            if reading.words.len() != 1
                || !reading.words[0]
                    .candidates
                    .iter()
                    .any(|c| c.text == expected_norm && c.source == CandidateSource::Known)
            {
                missed.push((raw_word.to_owned(), form_runes));
            }
        }
    }

    eprintln!(
        "extract completeness: tested={total_tested} skipped={skipped_non_word} missed={}",
        missed.len()
    );
    assert!(
        total_tested > 4_000,
        "unexpectedly small extract: {total_tested}"
    );
    assert!(
        missed.is_empty(),
        "missed {}/{total_tested} lemmas (skipped {skipped_non_word}): {:?}",
        missed.len(),
        &missed[..missed.len().min(10)]
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]
    #[test]
    fn reading_longer_multi_rule_words_without_rune_keys_is_complete_and_sound(
        onset in prop_oneof![
            Just(""), Just("h"), Just("f"), Just("þ"), Just("t"), Just("k"),
            Just("b"), Just("d"), Just("g"), Just("s"), Just("m"), Just("n"),
            Just("l"), Just("r"), Just("w"), Just("hw"), Just("kw"), Just("gw"),
        ],
        v1 in prop_oneof![Just("a"), Just("ā"), Just("e"), Just("ē"), Just("ē₂"), Just("i"), Just("ī"), Just("u"), Just("ū")],
        m1 in prop_oneof![Just("nd"), Just("nt"), Just("mp"), Just("ngw"), Just("nk"), Just("tt"), Just("nn"), Just("l"), Just("r"), Just("k")],
        v2 in prop_oneof![Just("a"), Just("e"), Just("i"), Just("u"), Just("ai"), Just("au"), Just("eu")],
        m2 in prop_oneof![Just("nd"), Just("mb"), Just("ll"), Just("r"), Just("d"), Just("b"), Just("g"), Just("s"), Just("n")],
        v3 in prop_oneof![Just("a"), Just("ā"), Just("ą"), Just("i"), Just("ī"), Just("ō"), Just("ô"), Just("u"), Just("ū")],
        coda in prop_oneof![Just(""), Just("z"), Just("n")],
        use_nfd in any::<bool>(),
        with_asterisk in any::<bool>(),
    ) {
        let alpha = Alphabet::builtin();
        let canonical = format!("{onset}{v1}{m1}{v2}{m2}{v3}{coda}");
        let mut input = if use_nfd {
            canonical.nfd().collect::<String>()
        } else {
            canonical.clone()
        };
        if with_asterisk {
            input.insert(0, '*');
        }

        // Known-only lexicon (zero by_rune_key hits) verifies that rule inversion finds the exact
        // source spelling within the 500-candidate budget even for 10+ rune multi-rule words.
        let mut lex = MockLexicon::default();
        lex.insert_known(
            "gem-pro",
            &canonical,
            LexiconHit {
                candidate: canonical.clone(),
                entry_id: "complete-lemma".to_owned(),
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
                max_alternatives: 16,
                trace: false,
            })
            .unwrap();

        let mut forms = vec![rendered.text.clone()];
        forms.extend(rendered.alternatives.iter().map(|a| a.text.clone()));

        for (idx, runes) in forms.iter().enumerate() {
            let r1 = alpha
                .read(
                    &ReadRequest {
                        runes,
                        pairing: Some("gem-pro.elder-futhark"),
                        max_candidates: 50,
                    },
                    Some(&lex),
                )
                .unwrap();
            if idx == 0 {
                let r2 = alpha
                    .read(
                        &ReadRequest {
                            runes,
                            pairing: Some("gem-pro.elder-futhark"),
                            max_candidates: 50,
                        },
                        Some(&lex),
                    )
                    .unwrap();
                prop_assert_eq!(&r1, &r2);
            }
            prop_assert_eq!(r1.words.len(), 1);
            let cands = &r1.words[0].candidates;
            prop_assert!(cands.len() <= 50);
            prop_assert!(
                cands.iter().any(|c| c.text == canonical && c.source == CandidateSource::Known),
                "reading {:?} (from {:?}) did not recover {:?}; top: {:?}",
                runes,
                input,
                canonical,
                cands.iter().take(10).map(|c| c.text.as_str()).collect::<Vec<_>>()
            );
            for cand in cands {
                prop_assert!(
                    candidate_writes_back(alpha, &cand.text, runes),
                    "candidate {:?} did not write back to {:?}",
                    cand.text,
                    runes
                );
            }
        }
    }
}

proptest! {
    #[test]
    fn every_candidate_returned_without_lexicon_writes_back_to_input_runes(
        units in prop::collection::vec(
            prop_oneof![
                Just("a"), Just("ā"), Just("ą"),
                Just("e"), Just("ē"), Just("ē₂"),
                Just("i"), Just("ī"), Just("į"),
                Just("ō"), Just("ô"),
                Just("u"), Just("ū"), Just("ų"),
                Just("þ"), Just("hw"), Just("kw"), Just("gw"),
                Just("h"), Just("f"), Just("p"), Just("t"), Just("k"),
                Just("b"), Just("d"), Just("g"), Just("s"), Just("z"),
                Just("m"), Just("n"), Just("l"), Just("r"), Just("j"), Just("w"),
            ],
            1..=7
        ),
        max_candidates in 1u8..=50u8,
    ) {
        let alpha = Alphabet::builtin();
        let canonical = units.concat();
        let rendered = alpha
            .write(&WriteRequest {
                text: &canonical,
                pairing: "gem-pro.elder-futhark",
                separator: None,
                direction: None,
                max_alternatives: 16,
                trace: false,
            })
            .unwrap();

        let mut forms = vec![rendered.text.clone()];
        forms.extend(rendered.alternatives.iter().map(|a| a.text.clone()));

        for runes in forms {
            let reading = alpha
                .read(
                    &ReadRequest {
                        runes: &runes,
                        pairing: Some("gem-pro.elder-futhark"),
                        max_candidates,
                    },
                    None,
                )
                .unwrap();
            prop_assert_eq!(reading.words.len(), 1);
            let cands = &reading.words[0].candidates;
            prop_assert!(cands.len() <= usize::from(max_candidates));
            for cand in cands {
                prop_assert!(
                    candidate_writes_back(alpha, &cand.text, &runes),
                    "candidate {:?} (from runes {:?}) did not write back",
                    cand.text,
                    runes
                );
            }
        }
    }
}
