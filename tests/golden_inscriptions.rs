//! Golden test suite for real Elder Futhark inscriptions, docs/spec.md spelling rule
//! examples, and bidirectional conformance vectors (`tests/vectors/golden_inscriptions.toml`).

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use unicode_normalization::UnicodeNormalization;
use wurda_alphabet::{
    Alphabet, CandidateSource, Direction, HitKind, Lexicon, LexiconHit, ReadRequest, RuleCheck,
    RuleStatus, RuneKey, Separator, WarningKind, WriteRequest,
};

const GOLDEN_TOML: &str = include_str!("vectors/golden_inscriptions.toml");
const SOURCES_TOML: &str = include_str!("../data/sources.toml");

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SourcesDoc {
    #[allow(dead_code)]
    format_version: u32,
    source: Vec<SourceEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceEntry {
    id: String,
    #[allow(dead_code)]
    title: String,
    #[allow(dead_code)]
    authors: Option<Vec<String>>,
    #[allow(dead_code)]
    year: Option<u16>,
    #[allow(dead_code)]
    publisher: Option<String>,
    #[allow(dead_code)]
    doi: Option<String>,
    #[allow(dead_code)]
    url: Option<String>,
    #[allow(dead_code)]
    reference: String,
    #[allow(dead_code)]
    note: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GoldenFile {
    format_version: u32,
    inscription: Vec<InscriptionVector>,
    rule_example: Vec<RuleExampleVector>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct InscriptionVector {
    id: String,
    name: String,
    corpus_id: String,
    edition: String,
    date: String,
    sources: Vec<String>,
    #[serde(default)]
    pairing: Option<String>,
    #[serde(default)]
    script: Option<String>,
    runes: String,
    expected_transliteration: String,
    separator: Separator,
    expected_spaced_runes: Option<String>,
    expected_spaced_transliteration: Option<String>,
    row_order: Option<String>,
    #[serde(default)]
    expected_disputed_letters: Vec<String>,
    #[serde(default)]
    expected_unattested_letters: Vec<String>,
    #[serde(default)]
    words: Vec<InscriptionWordVector>,
    note: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct InscriptionWordVector {
    runes: String,
    transliteration: String,
    write_input: Option<String>,
    expected_read: Option<String>,
    expected_write_runes: Option<String>,
    #[serde(default)]
    expect_bare_read: bool,
    #[serde(default)]
    expect_rune_key_read: bool,
    #[serde(default)]
    disputed: bool,
    mode: WordMode,
    note: String,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum WordMode {
    Bidirectional,
    InscriptionReading,
    DocumentedDeviation,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RuleExampleVector {
    rule_id: String,
    status: RuleStatus,
    check: RuleCheck,
    sources: Vec<String>,
    edition: String,
    #[serde(default)]
    pairing: Option<String>,
    input: String,
    separator: Option<Separator>,
    direction: Option<Direction>,
    expected_main_runes: String,
    expected_main_transliteration: String,
    expected_read_target: String,
    #[serde(default)]
    expect_bare_read: bool,
    #[serde(default)]
    expected_trace_rules: Vec<String>,
    #[serde(default)]
    alternatives: Vec<RuleAltVector>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RuleAltVector {
    runes: String,
    transliteration: String,
    toggled_rule: String,
    status: RuleStatus,
    check: RuleCheck,
}

#[derive(Default)]
struct GoldenLexicon {
    by_key: BTreeMap<String, Vec<LexiconHit>>,
    entries: BTreeMap<String, Vec<LexiconHit>>,
}

impl GoldenLexicon {
    fn insert_known(&mut self, bare_word: &str) {
        let norm: String = bare_word.nfc().collect();
        let key = norm.to_lowercase();
        self.entries.entry(key).or_default().push(LexiconHit {
            candidate: norm,
            entry_id: format!("golden:{bare_word}"),
            detail: None,
            kind: HitKind::Lemma,
            weight: 100,
        });
    }

    fn insert_rune_key(&mut self, key: &str, hit: LexiconHit) {
        self.by_key.entry(key.to_owned()).or_default().push(hit);
    }
}

impl Lexicon for GoldenLexicon {
    fn by_rune_key(&self, key: &RuneKey) -> Vec<LexiconHit> {
        self.by_key.get(key.as_str()).cloned().unwrap_or_default()
    }

    fn known(&self, language: &str, candidates: &[&str]) -> Vec<LexiconHit> {
        if !matches!(language, "gem-pro" | "non" | "ang") {
            return Vec::new();
        }
        let mut out = Vec::new();
        for cand in candidates {
            let trimmed: String = cand.trim_start_matches('*').nfc().collect();
            let folded = trimmed.to_lowercase();
            if let Some(hits) = self.entries.get(&folded) {
                for hit in hits {
                    if language != "gem-pro" || hit.candidate == trimmed {
                        out.push(hit.clone());
                    }
                }
            }
        }
        out
    }
}

fn load_golden() -> (GoldenFile, BTreeSet<String>) {
    let sources_doc: SourcesDoc = toml::from_str(SOURCES_TOML).expect("parse data/sources.toml");
    let source_ids: BTreeSet<String> = sources_doc.source.into_iter().map(|s| s.id).collect();
    let golden: GoldenFile =
        toml::from_str(GOLDEN_TOML).expect("parse tests/vectors/golden_inscriptions.toml");
    assert_eq!(golden.format_version, 1);
    (golden, source_ids)
}

fn lookup_rule_status_check(
    alpha: &Alphabet,
    pairing_id: &str,
    rule_id: &str,
) -> (RuleStatus, RuleCheck) {
    let pairing = alpha
        .pairings()
        .iter()
        .find(|p| p.id == pairing_id)
        .unwrap_or_else(|| panic!("unknown pairing '{pairing_id}' in golden vectors"));
    let ortho = alpha
        .orthography_profiles()
        .iter()
        .find(|p| p.id == pairing.orthography.id)
        .expect("orthography profile");
    if let Some(dir) = ortho.direction.as_ref()
        && dir.id == rule_id
    {
        return (dir.status, dir.check);
    }
    if let Some(rule) = ortho.rule.iter().find(|r| r.id == rule_id) {
        return (rule.status, rule.check);
    }
    let phon = alpha
        .phonology_profiles()
        .iter()
        .find(|p| p.id == pairing.phonology.id)
        .expect("phonology profile");
    let prule = phon
        .rule
        .iter()
        .find(|r| r.id == rule_id)
        .unwrap_or_else(|| {
            panic!("unknown rule_id '{rule_id}' in pairing '{pairing_id}' in golden vectors")
        });
    (prule.status, prule.check)
}

fn candidate_writes_back(
    alpha: &Alphabet,
    pairing_id: &str,
    candidate: &str,
    canonical_runes: &str,
) -> bool {
    let Ok(rendered) = alpha.write(&WriteRequest {
        text: candidate,
        pairing: pairing_id,
        separator: Some(Separator::None),
        direction: None,
        max_alternatives: 16,
        trace: false,
    }) else {
        return false;
    };
    rendered.text == canonical_runes
        || rendered
            .alternatives
            .iter()
            .any(|alt| alt.text == canonical_runes)
}

#[test]
fn golden_vectors_metadata_sources_and_statuses_match_profile() {
    let (golden, valid_sources) = load_golden();
    let alpha = Alphabet::builtin();

    let mut seen_ids = BTreeSet::new();
    for insc in &golden.inscription {
        assert!(
            seen_ids.insert(insc.id.as_str()),
            "duplicate inscription id {}",
            insc.id
        );
        assert!(!insc.name.trim().is_empty());
        assert!(!insc.corpus_id.trim().is_empty());
        assert!(!insc.edition.trim().is_empty());
        assert!(!insc.date.trim().is_empty());
        assert!(!insc.note.trim().is_empty());
        assert!(
            !insc.sources.is_empty(),
            "inscription {} must cite at least one source",
            insc.id
        );
        for src in &insc.sources {
            assert!(
                valid_sources.contains(src),
                "inscription {} cites unknown source '{}'",
                insc.id,
                src
            );
        }
        for w in &insc.words {
            assert!(!w.note.trim().is_empty());
            if w.disputed {
                assert_eq!(w.mode, WordMode::InscriptionReading);
            }
        }
    }

    for required in [
        "vimose-comb",
        "gallehus-horn",
        "kylver-stone",
        "tune-stone-witadahalaiban",
        "tune-stone-hlaiban",
    ] {
        assert!(
            seen_ids.contains(required),
            "missing required golden inscription '{required}'"
        );
    }

    for ex in &golden.rule_example {
        assert!(!ex.edition.trim().is_empty());
        assert!(
            !ex.sources.is_empty(),
            "rule_example {} ({}) must cite sources",
            ex.rule_id,
            ex.input
        );
        for src in &ex.sources {
            assert!(
                valid_sources.contains(src),
                "rule_example {} cites unknown source '{}'",
                ex.rule_id,
                src
            );
        }
        let ex_pairing = ex.pairing.as_deref().unwrap_or("gem-pro.elder-futhark");
        let (expected_status, expected_check) =
            lookup_rule_status_check(alpha, ex_pairing, &ex.rule_id);
        assert_eq!(
            (ex.status, ex.check),
            (expected_status, expected_check),
            "rule_example {} status/check drifted from profile",
            ex.rule_id
        );
        for alt in &ex.alternatives {
            let (alt_status, alt_check) =
                lookup_rule_status_check(alpha, ex_pairing, &alt.toggled_rule);
            assert_eq!(
                (alt.status, alt.check),
                (alt_status, alt_check),
                "alternative {} status/check drifted from profile",
                alt.toggled_rule
            );
        }
    }
}

#[test]
fn golden_inscriptions_pass_bidirectionally_with_documented_deviations() {
    let (golden, _) = load_golden();
    let alpha = Alphabet::builtin();

    for insc in &golden.inscription {
        let pairing_id = insc.pairing.as_deref().unwrap_or("gem-pro.elder-futhark");
        let script_id = insc.script.as_deref().unwrap_or("elder-futhark");
        // 1. Transliteration round-trip for the inscription carving (including dividers as carved).
        let tr = alpha
            .transliterate(script_id, &insc.runes)
            .unwrap_or_else(|e| panic!("transliterate failed for {}: {e}", insc.id));
        assert_eq!(tr, insc.expected_transliteration, "insc {}", insc.id);
        let back = alpha
            .from_transliteration(script_id, &tr)
            .unwrap_or_else(|e| panic!("from_transliteration failed for {}: {e}", insc.id));
        assert_eq!(back, insc.runes, "insc {}", insc.id);

        if let (Some(spaced_runes), Some(spaced_tr)) = (
            insc.expected_spaced_runes.as_deref(),
            insc.expected_spaced_transliteration.as_deref(),
        ) {
            assert_eq!(
                alpha.transliterate(script_id, spaced_runes).unwrap(),
                spaced_tr,
                "spaced transliteration mismatch for {}",
                insc.id
            );
            assert_eq!(
                alpha.from_transliteration(script_id, spaced_tr).unwrap(),
                spaced_runes,
                "spaced from_transliteration mismatch for {}",
                insc.id
            );
        }

        // 2. Row order and period/disputed warnings on reading the carving.
        if let Some(row_name) = insc.row_order.as_deref() {
            let script = alpha
                .scripts()
                .iter()
                .find(|s| s.id == script_id)
                .unwrap_or_else(|| panic!("missing script '{script_id}'"));
            let order = script
                .row_orders
                .get(row_name)
                .unwrap_or_else(|| panic!("missing row order '{row_name}'"));
            let row_chars: String = order
                .iter()
                .map(|id| {
                    script
                        .letters
                        .iter()
                        .find(|l| &l.id == id)
                        .and_then(|l| l.char.as_deref())
                        .expect("letter char")
                })
                .collect::<Vec<_>>()
                .join("");
            assert_eq!(row_chars, insc.runes, "row order mismatch for {}", insc.id);
        }

        let full_read = alpha
            .read(&ReadRequest::new(&insc.runes, Some(pairing_id)), None)
            .unwrap_or_else(|e| panic!("read failed for {}: {e}", insc.id));
        assert_eq!(full_read.transliteration, insc.expected_transliteration);
        for disputed_id in &insc.expected_disputed_letters {
            assert!(
                full_read.warnings.iter().any(|w| {
                    w.kind == WarningKind::DisputedSoundValue
                        && w.subject.as_deref() == Some(disputed_id.as_str())
                }),
                "missing disputed warning for {disputed_id} on {}",
                insc.id
            );
        }
        // Verifies current Reader behavior emitting period-attestation warnings alongside Writer's
        // spec-defined warnings for letters first attested ~400 (`pertho`, `eihwaz`, `ingwaz`).
        for unattested_id in &insc.expected_unattested_letters {
            assert!(
                full_read.warnings.iter().any(|w| {
                    w.kind == WarningKind::UnattestedInPeriod
                        && w.subject.as_deref() == Some(unattested_id.as_str())
                }),
                "missing unattested warning for {unattested_id} on {}",
                insc.id
            );
        }

        // 3. Per-word bidirectional read/write or documented variation.
        for word in &insc.words {
            assert_eq!(
                alpha.transliterate(script_id, &word.runes).unwrap(),
                word.transliteration
            );

            match word.mode {
                WordMode::Bidirectional | WordMode::InscriptionReading => {
                    if let Some(write_input) = word.write_input.as_deref() {
                        let written = alpha
                            .write(&WriteRequest {
                                text: write_input,
                                pairing: pairing_id,
                                separator: Some(insc.separator),
                                direction: None,
                                max_alternatives: 16,
                                trace: true,
                            })
                            .unwrap_or_else(|e| panic!("write failed for {write_input}: {e}"));
                        let written2 = alpha
                            .write(&WriteRequest {
                                text: write_input,
                                pairing: pairing_id,
                                separator: Some(insc.separator),
                                direction: None,
                                max_alternatives: 16,
                                trace: true,
                            })
                            .unwrap();
                        assert_eq!(written, written2, "write must be deterministic");
                        assert!(
                            written.text == word.runes
                                || written.alternatives.iter().any(|a| a.text == word.runes),
                            "expected {write_input} ({}) to write {}, got main={} alts={:?}",
                            insc.id,
                            word.runes,
                            written.text,
                            written.alternatives
                        );
                    }

                    let bare_read = alpha
                        .read(
                            &ReadRequest {
                                runes: &word.runes,
                                pairing: Some(pairing_id),
                                max_candidates: 50,
                            },
                            None,
                        )
                        .unwrap();
                    assert_eq!(bare_read.words.len(), 1);
                    assert!(!bare_read.words[0].candidates.is_empty());
                    for cand in &bare_read.words[0].candidates {
                        assert!(candidate_writes_back(
                            alpha,
                            pairing_id,
                            &cand.text,
                            &word.runes
                        ));
                    }

                    if let Some(expected) = word.expected_read.as_deref() {
                        if word.expect_bare_read {
                            assert!(
                                bare_read.words[0]
                                    .candidates
                                    .iter()
                                    .any(|c| c.text == expected),
                                "bare read (lexicon = None) for {} ({}) missed {:?}; got {:?}",
                                word.runes,
                                insc.id,
                                expected,
                                bare_read.words[0]
                                    .candidates
                                    .iter()
                                    .map(|c| c.text.as_str())
                                    .collect::<Vec<_>>()
                            );
                        }

                        let mut lex = GoldenLexicon::default();
                        lex.insert_known(expected);
                        if word.expect_rune_key_read {
                            // First confirm the word genuinely truncates under known-only expansion.
                            let probe_read = alpha
                                .read(
                                    &ReadRequest {
                                        runes: &word.runes,
                                        pairing: Some(pairing_id),
                                        max_candidates: 50,
                                    },
                                    Some(&lex),
                                )
                                .unwrap();
                            assert!(
                                probe_read.words[0].truncated,
                                "expect_rune_key_read set on {} ({}) even though known-only read did not truncate",
                                word.runes, insc.id
                            );
                            for rk in alpha.rune_keys(pairing_id, expected).unwrap() {
                                lex.insert_rune_key(
                                    rk.as_str(),
                                    LexiconHit {
                                        candidate: expected.to_owned(),
                                        entry_id: format!("golden:{expected}"),
                                        detail: None,
                                        kind: HitKind::Lemma,
                                        weight: 100,
                                    },
                                );
                            }
                        }
                        let known_read = alpha
                            .read(
                                &ReadRequest {
                                    runes: &word.runes,
                                    pairing: Some(pairing_id),
                                    max_candidates: 50,
                                },
                                Some(&lex),
                            )
                            .unwrap();
                        let known_read2 = alpha
                            .read(
                                &ReadRequest {
                                    runes: &word.runes,
                                    pairing: Some(pairing_id),
                                    max_candidates: 50,
                                },
                                Some(&lex),
                            )
                            .unwrap();
                        assert_eq!(known_read, known_read2, "read must be deterministic");
                        let expected_ok = if word.expect_rune_key_read {
                            known_read.words[0].candidates.iter().any(|c| {
                                c.text.to_lowercase() == expected.to_lowercase()
                                    && matches!(c.source, CandidateSource::RuneKey(_))
                            })
                        } else {
                            known_read.words[0].candidates.iter().any(|c| {
                                c.text.to_lowercase() == expected.to_lowercase()
                                    && c.source == CandidateSource::Known
                            })
                        };
                        assert!(
                            expected_ok,
                            "reading {} ({}) missed expected {:?}; got {:?}",
                            word.runes,
                            insc.id,
                            expected,
                            known_read.words[0]
                                .candidates
                                .iter()
                                .map(|c| c.text.as_str())
                                .collect::<Vec<_>>()
                        );
                    }
                }
                WordMode::DocumentedDeviation => {
                    let write_input = word
                        .write_input
                        .as_deref()
                        .expect("deviation word needs write_input");
                    let expected_write = word
                        .expected_write_runes
                        .as_deref()
                        .expect("deviation word needs expected_write_runes");
                    let written = alpha
                        .write(&WriteRequest {
                            text: write_input,
                            pairing: pairing_id,
                            separator: Some(insc.separator),
                            direction: None,
                            max_alternatives: 16,
                            trace: true,
                        })
                        .unwrap_or_else(|e| panic!("write failed for {write_input}: {e}"));
                    assert_eq!(
                        written.text, expected_write,
                        "deviation write mismatch for {write_input} ({})",
                        insc.id
                    );
                    let dev_read = alpha
                        .read(&ReadRequest::new(&word.runes, Some(pairing_id)), None)
                        .unwrap();
                    assert_eq!(dev_read.words.len(), 1);
                    assert!(
                        !dev_read.words[0].candidates.is_empty(),
                        "deviation word {} returned no read candidates",
                        word.runes
                    );
                    for cand in &dev_read.words[0].candidates {
                        assert!(candidate_writes_back(
                            alpha,
                            pairing_id,
                            &cand.text,
                            &word.runes
                        ));
                    }
                }
            }
        }
    }
}

#[test]
fn golden_spec_rule_examples_pass_bidirectionally_and_emit_expected_trace() {
    let (golden, _) = load_golden();
    let alpha = Alphabet::builtin();

    for ex in &golden.rule_example {
        let pairing_id = ex.pairing.as_deref().unwrap_or("gem-pro.elder-futhark");
        let rendered = alpha
            .write(&WriteRequest {
                text: &ex.input,
                pairing: pairing_id,
                separator: ex.separator,
                direction: ex.direction,
                max_alternatives: 16,
                trace: true,
            })
            .unwrap_or_else(|e| panic!("write failed for {} ({}): {e}", ex.input, ex.rule_id));

        assert_eq!(
            rendered.text, ex.expected_main_runes,
            "main runes mismatch for {} ({})",
            ex.input, ex.rule_id
        );
        assert_eq!(
            rendered.transliteration, ex.expected_main_transliteration,
            "main transliteration mismatch for {} ({})",
            ex.input, ex.rule_id
        );
        if let Some(dir) = ex.direction {
            assert_eq!(rendered.direction, dir);
        }

        for expected_rule in &ex.expected_trace_rules {
            assert!(
                rendered.trace.iter().any(|s| s.rule == *expected_rule),
                "expected trace rule '{}' for {} ({}); trace={:?}",
                expected_rule,
                ex.input,
                ex.rule_id,
                rendered
                    .trace
                    .iter()
                    .map(|s| s.rule.as_str())
                    .collect::<Vec<_>>()
            );
        }

        for expected_alt in &ex.alternatives {
            let found = rendered
                .alternatives
                .iter()
                .find(|a| a.text == expected_alt.runes)
                .unwrap_or_else(|| {
                    panic!(
                        "missing alternative {} for {} ({}); got {:?}",
                        expected_alt.runes, ex.input, ex.rule_id, rendered.alternatives
                    )
                });
            assert_eq!(found.transliteration, expected_alt.transliteration);
            assert!(
                found
                    .toggled
                    .iter()
                    .any(|t| t.rule == expected_alt.toggled_rule && t.active),
                "missing toggled rule '{}' on alternative for {}",
                expected_alt.toggled_rule,
                ex.input
            );
        }

        let target_words: Vec<&str> = ex.expected_read_target.split_whitespace().collect();
        let mut lex = GoldenLexicon::default();
        for w in &target_words {
            lex.insert_known(w);
        }

        let mut rune_forms = vec![rendered.text.as_str()];
        for alt in &ex.alternatives {
            rune_forms.push(alt.runes.as_str());
        }
        for runes in rune_forms {
            if ex.expect_bare_read && target_words.len() == 1 {
                let bare = alpha
                    .read(
                        &ReadRequest {
                            runes,
                            pairing: Some(pairing_id),
                            max_candidates: 50,
                        },
                        None,
                    )
                    .unwrap();
                assert!(
                    bare.words[0]
                        .candidates
                        .iter()
                        .any(|c| c.text == target_words[0]),
                    "bare read {runes:?} missed expected {:?}",
                    target_words[0]
                );
            }
            let reading = alpha
                .read(
                    &ReadRequest {
                        runes,
                        pairing: Some(pairing_id),
                        max_candidates: 50,
                    },
                    Some(&lex),
                )
                .unwrap();
            assert_eq!(
                reading.words.len(),
                target_words.len(),
                "word count mismatch reading {runes:?} for {:?}",
                ex.input
            );
            for (word_read, expected_word) in reading.words.iter().zip(target_words.iter()) {
                assert!(
                    word_read.candidates.iter().any(|c| {
                        c.text.to_lowercase() == expected_word.to_lowercase()
                            && c.source == CandidateSource::Known
                    }),
                    "reading {runes:?} missed expected {expected_word:?}; got {:?}",
                    word_read
                        .candidates
                        .iter()
                        .map(|c| c.text.as_str())
                        .collect::<Vec<_>>()
                );
            }
        }
    }
}

#[test]
fn golden_inscriptions_exercise_rune_key_lookup() {
    let alpha = Alphabet::builtin();
    let mut lex = GoldenLexicon::default();
    lex.insert_rune_key(
        "elder-futhark.early@1:harja",
        LexiconHit {
            candidate: "harja".to_owned(),
            entry_id: "insc:dr207".to_owned(),
            detail: Some("Vimose comb (DR 207)".to_owned()),
            kind: HitKind::InscriptionReading,
            weight: 200,
        },
    );
    lex.insert_rune_key(
        "elder-futhark.early@1:tawido",
        LexiconHit {
            candidate: "*tawidō".to_owned(),
            entry_id: "insc:dr12:tawido".to_owned(),
            detail: Some("Gallehus horn (DR 12)".to_owned()),
            kind: HitKind::Lemma,
            weight: 150,
        },
    );

    let vimose = alpha
        .read(
            &ReadRequest::new("ᚺᚨᚱᛃᚨ", Some("gem-pro.elder-futhark")),
            Some(&lex),
        )
        .unwrap();
    let top_vimose = &vimose.words[0].candidates[0];
    assert_eq!(top_vimose.text, "harja");
    assert_eq!(top_vimose.entry_id.as_deref(), Some("insc:dr207"));
    assert_eq!(
        top_vimose.source,
        CandidateSource::RuneKey(HitKind::InscriptionReading)
    );
    assert!(top_vimose.score >= 4_000_000);

    let tawido = alpha
        .read(
            &ReadRequest::new("ᛏᚨᚹᛁᛞᛟ", Some("gem-pro.elder-futhark")),
            Some(&lex),
        )
        .unwrap();
    let top_tawido = &tawido.words[0].candidates[0];
    assert_eq!(top_tawido.text, "tawidō");
    assert_eq!(top_tawido.entry_id.as_deref(), Some("insc:dr12:tawido"));
    assert_eq!(top_tawido.source, CandidateSource::RuneKey(HitKind::Lemma));
    assert!(top_tawido.score >= 3_000_000);
}

#[test]
fn younger_futhark_golden_coverage_meets_minimum_counts() {
    let (golden, _) = load_golden();
    let yf: Vec<&InscriptionVector> = golden
        .inscription
        .iter()
        .filter(|i| {
            i.pairing
                .as_deref()
                .is_some_and(|p| p.starts_with("non.younger-futhark."))
        })
        .collect();
    assert!(
        yf.len() >= 15,
        "expected >= 15 Younger Futhark golden inscriptions, got {}",
        yf.len()
    );
    let tagged_lb = yf
        .iter()
        .filter(|i| i.note.contains("Runtyper: långkvist"))
        .count();
    let tagged_st = yf
        .iter()
        .filter(|i| i.note.contains("Runtyper: kortkvist"))
        .count();
    let tagged_sl = yf
        .iter()
        .filter(|i| i.note.contains("Runtyper: stavlösa") || i.note.contains("och stavlösa"))
        .count();
    assert!(
        tagged_lb >= 4,
        "expected >= 4 tagged långkvist, got {tagged_lb}"
    );
    assert!(
        tagged_st >= 4,
        "expected >= 4 tagged kortkvist, got {tagged_st}"
    );
    assert!(
        tagged_sl >= 4,
        "expected >= 4 tagged stavlösa, got {tagged_sl}"
    );
}

#[test]
fn golden_younger_futhark_exercise_shared_rune_key_lookup() {
    let alpha = Alphabet::builtin();
    let mut lex = GoldenLexicon::default();
    for (tr, lemma, id) in [
        ("kunukR", "konungʀ", "insc:dr42:konungR"),
        ("haraltr", "Haraldr", "insc:dr42:haraldr"),
        ("þikn", "þegn", "insc:so151:þegn"),
        ("skib", "skip", "insc:u778:skip"),
        ("stain", "steinn", "insc:so167:steinn"),
    ] {
        lex.insert_rune_key(
            &format!("younger-futhark@1:{tr}"),
            LexiconHit {
                candidate: lemma.to_owned(),
                entry_id: id.to_owned(),
                detail: Some(id.to_owned()),
                kind: HitKind::InscriptionReading,
                weight: 200,
            },
        );
    }

    for (pairing, runes, expected) in [
        ("non.younger-futhark.long-branch", "ᚴᚢᚾᚢᚴᛦ", "konungʀ"),
        ("non.younger-futhark.short-twig", "ᚴᚢᚿᚢᚴᛧ", "konungʀ"),
        ("non.younger-futhark.staveless", "ᚴᚢᚿᚢᚴᛦ", "konungʀ"),
        ("non.younger-futhark.long-branch", "ᚼᛅᚱᛅᛚᛏᚱ", "Haraldr"),
        ("non.younger-futhark.short-twig", "ᚽᛆᚱᛆᛚᛐᚱ", "Haraldr"),
        ("non.younger-futhark.staveless", "ᚽᛆᚱᛆᛚᛐᚱ", "Haraldr"),
        ("non.younger-futhark.long-branch", "ᚦᛁᚴᚾ", "þegn"),
        ("non.younger-futhark.short-twig", "ᚦᛁᚴᚿ", "þegn"),
        ("non.younger-futhark.staveless", "ᚦᛁᚴᚿ", "þegn"),
        ("non.younger-futhark.long-branch", "ᛋᚴᛁᛒ", "skip"),
        ("non.younger-futhark.short-twig", "ᛌᚴᛁᛓ", "skip"),
        ("non.younger-futhark.staveless", "ᛌᚴᛁᛓ", "skip"),
        ("non.younger-futhark.long-branch", "ᛋᛏᛅᛁᚾ", "steinn"),
        ("non.younger-futhark.short-twig", "ᛌᛐᛆᛁᚿ", "steinn"),
        ("non.younger-futhark.staveless", "ᛌᛐᛆᛁᚿ", "steinn"),
    ] {
        let reading = alpha
            .read(&ReadRequest::new(runes, Some(pairing)), Some(&lex))
            .unwrap();
        let top = &reading.words[0].candidates[0];
        assert_eq!(top.text, expected, "{pairing} {runes}");
        assert_eq!(
            top.source,
            CandidateSource::RuneKey(HitKind::InscriptionReading)
        );
        assert!(top.score >= 4_000_000);
    }
}
