//! Golden test suite for real Elder Futhark inscriptions, docs/spec.md spelling rule
//! examples, and bidirectional conformance vectors (`tests/vectors/golden_inscriptions.toml`).

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use unicode_normalization::UnicodeNormalization;
use wurda_alphabet::{
    Alphabet, CandidateSource, Direction, HitKind, Lexicon, LexiconHit, ReadRequest, RuneKey,
    Separator, WarningKind, WriteRequest,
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
    runes: String,
    expected_transliteration: String,
    separator: Separator,
    expected_divider_runes: Option<String>,
    expected_divider_transliteration: Option<String>,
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
    pgmc_spelling: String,
    expected_read: Option<String>,
    expected_write_runes: Option<String>,
    mode: WordMode,
    note: String,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum WordMode {
    Bidirectional,
    DocumentedDeviation,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RuleExampleVector {
    rule_id: String,
    sources: Vec<String>,
    edition: String,
    input: String,
    separator: Option<Separator>,
    direction: Option<Direction>,
    expected_main_runes: String,
    expected_main_transliteration: String,
    expected_read_target: String,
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
}

#[derive(Default)]
struct KnownWordLexicon {
    entries: BTreeMap<String, Vec<LexiconHit>>,
}

impl KnownWordLexicon {
    fn insert(&mut self, bare_word: &str) {
        let norm: String = bare_word.nfc().collect();
        self.entries
            .entry(norm.clone())
            .or_default()
            .push(LexiconHit {
                candidate: norm,
                entry_id: format!("golden:{bare_word}"),
                detail: None,
                kind: HitKind::Lemma,
                weight: 100,
            });
    }
}

impl Lexicon for KnownWordLexicon {
    fn by_rune_key(&self, _key: &RuneKey) -> Vec<LexiconHit> {
        Vec::new()
    }

    fn known(&self, language: &str, candidates: &[&str]) -> Vec<LexiconHit> {
        if language != "gem-pro" {
            return Vec::new();
        }
        let mut out = Vec::new();
        for cand in candidates {
            let trimmed: String = cand.trim_start_matches('*').nfc().collect();
            if let Some(hits) = self.entries.get(&trimmed) {
                out.extend(hits.iter().cloned());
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

fn candidate_writes_back(alpha: &Alphabet, candidate: &str, canonical_runes: &str) -> bool {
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
    rendered.text == canonical_runes
        || rendered
            .alternatives
            .iter()
            .any(|alt| alt.text == canonical_runes)
}

#[test]
fn golden_vectors_metadata_and_sources_are_complete_and_valid() {
    let (golden, valid_sources) = load_golden();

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
    }
}

#[test]
fn golden_inscriptions_pass_bidirectionally_with_documented_deviations() {
    let (golden, _) = load_golden();
    let alpha = Alphabet::builtin();

    for insc in &golden.inscription {
        // 1. Transliteration round-trip for the inscription carving.
        let tr = alpha
            .transliterate("elder-futhark", &insc.runes)
            .unwrap_or_else(|e| panic!("transliterate failed for {}: {e}", insc.id));
        assert_eq!(tr, insc.expected_transliteration, "insc {}", insc.id);
        let back = alpha
            .from_transliteration("elder-futhark", &tr)
            .unwrap_or_else(|e| panic!("from_transliteration failed for {}: {e}", insc.id));
        assert_eq!(back, insc.runes, "insc {}", insc.id);

        if let (Some(div_runes), Some(div_tr)) = (
            insc.expected_divider_runes.as_deref(),
            insc.expected_divider_transliteration.as_deref(),
        ) {
            assert_eq!(
                alpha.transliterate("elder-futhark", div_runes).unwrap(),
                div_tr,
                "divider transliteration mismatch for {}",
                insc.id
            );
            assert_eq!(
                alpha.from_transliteration("elder-futhark", div_tr).unwrap(),
                div_runes,
                "divider from_transliteration mismatch for {}",
                insc.id
            );
        }

        if let (Some(spaced_runes), Some(spaced_tr)) = (
            insc.expected_spaced_runes.as_deref(),
            insc.expected_spaced_transliteration.as_deref(),
        ) {
            assert_eq!(
                alpha.transliterate("elder-futhark", spaced_runes).unwrap(),
                spaced_tr,
                "spaced transliteration mismatch for {}",
                insc.id
            );
            assert_eq!(
                alpha
                    .from_transliteration("elder-futhark", spaced_tr)
                    .unwrap(),
                spaced_runes,
                "spaced from_transliteration mismatch for {}",
                insc.id
            );
        }

        // 2. Row order and period/disputed warnings (Kylver stone).
        if let Some(row_name) = insc.row_order.as_deref() {
            let script = alpha
                .scripts()
                .iter()
                .find(|s| s.id == "elder-futhark")
                .expect("elder-futhark script");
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
            .read(
                &ReadRequest::new(&insc.runes, Some("gem-pro.elder-futhark")),
                None,
            )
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

        // 3. Per-word bidirectional read/write or documented NWGmc / anaptyctic deviation.
        for word in &insc.words {
            assert_eq!(
                alpha.transliterate("elder-futhark", &word.runes).unwrap(),
                word.transliteration
            );
            let written = alpha
                .write(&WriteRequest {
                    text: &word.pgmc_spelling,
                    pairing: "gem-pro.elder-futhark",
                    separator: Some(insc.separator),
                    direction: None,
                    max_alternatives: 16,
                    trace: true,
                })
                .unwrap_or_else(|e| panic!("write failed for {}: {e}", word.pgmc_spelling));
            let written2 = alpha
                .write(&WriteRequest {
                    text: &word.pgmc_spelling,
                    pairing: "gem-pro.elder-futhark",
                    separator: Some(insc.separator),
                    direction: None,
                    max_alternatives: 16,
                    trace: true,
                })
                .unwrap();
            assert_eq!(written, written2, "write must be deterministic");

            match word.mode {
                WordMode::Bidirectional => {
                    let expected = word
                        .expected_read
                        .as_deref()
                        .expect("bidirectional word needs expected_read");
                    let matches_written = written.text == word.runes
                        || written.alternatives.iter().any(|a| a.text == word.runes);
                    assert!(
                        matches_written,
                        "expected {} ({}) to write {}, got main={} alts={:?}",
                        word.pgmc_spelling, insc.id, word.runes, written.text, written.alternatives
                    );

                    // Read without a lexicon and with a known lexicon entry.
                    let bare_read = alpha
                        .read(
                            &ReadRequest {
                                runes: &word.runes,
                                pairing: Some("gem-pro.elder-futhark"),
                                max_candidates: 50,
                            },
                            None,
                        )
                        .unwrap();
                    assert_eq!(bare_read.words.len(), 1);
                    for cand in &bare_read.words[0].candidates {
                        assert!(candidate_writes_back(alpha, &cand.text, &word.runes));
                    }

                    let mut lex = KnownWordLexicon::default();
                    lex.insert(expected);
                    let known_read = alpha
                        .read(
                            &ReadRequest {
                                runes: &word.runes,
                                pairing: Some("gem-pro.elder-futhark"),
                                max_candidates: 50,
                            },
                            Some(&lex),
                        )
                        .unwrap();
                    let known_read2 = alpha
                        .read(
                            &ReadRequest {
                                runes: &word.runes,
                                pairing: Some("gem-pro.elder-futhark"),
                                max_candidates: 50,
                            },
                            Some(&lex),
                        )
                        .unwrap();
                    assert_eq!(known_read, known_read2, "read must be deterministic");
                    assert!(
                        known_read.words[0]
                            .candidates
                            .iter()
                            .any(|c| c.text == expected && c.source == CandidateSource::Known),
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
                WordMode::DocumentedDeviation => {
                    let expected_write = word
                        .expected_write_runes
                        .as_deref()
                        .expect("deviation word needs expected_write_runes");
                    assert_eq!(
                        written.text, expected_write,
                        "deviation write mismatch for {} ({})",
                        word.pgmc_spelling, insc.id
                    );
                    let dev_read = alpha
                        .read(
                            &ReadRequest::new(&word.runes, Some("gem-pro.elder-futhark")),
                            None,
                        )
                        .unwrap();
                    assert_eq!(dev_read.words.len(), 1);
                    assert!(
                        !dev_read.words[0].candidates.is_empty(),
                        "deviation word {} returned no read candidates",
                        word.runes
                    );
                    for cand in &dev_read.words[0].candidates {
                        assert!(candidate_writes_back(alpha, &cand.text, &word.runes));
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
        let rendered = alpha
            .write(&WriteRequest {
                text: &ex.input,
                pairing: "gem-pro.elder-futhark",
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
        let mut lex = KnownWordLexicon::default();
        for w in &target_words {
            lex.insert(w);
        }

        let mut rune_forms = vec![rendered.text.as_str()];
        for alt in &ex.alternatives {
            rune_forms.push(alt.runes.as_str());
        }
        for runes in rune_forms {
            let reading = alpha
                .read(
                    &ReadRequest {
                        runes,
                        pairing: Some("gem-pro.elder-futhark"),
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
                    word_read
                        .candidates
                        .iter()
                        .any(|c| c.text == *expected_word && c.source == CandidateSource::Known),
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
fn reproduce_n_g_gw_sequence_trace_for_spec_review() {
    // Reproduces the `["n", "g", "gw"]` sequence flagged on `tests/orthography.rs`:
    // `n + g` assimilates to `[ŋ, g]` (`eld.ng` -> `ᛜ`), while the adjacent distinct labiovelar
    // `gʷ` (`eld.labiovelar.gw` -> `[g, w]`) renders `ᚷᚹ`, producing `ᛜᚷᚹ`.
    let alpha = Alphabet::builtin();
    let rendered = alpha
        .write(&WriteRequest {
            text: "nggw",
            pairing: "gem-pro.elder-futhark",
            separator: None,
            direction: None,
            max_alternatives: 4,
            trace: true,
        })
        .unwrap();
    assert_eq!(rendered.text, "ᛜᚷᚹ");
    assert_eq!(rendered.transliteration, "ŋgw");
    let rules_fired: Vec<&str> = rendered.trace.iter().map(|s| s.rule.as_str()).collect();
    assert!(rules_fired.contains(&"gem.velar-nasal"));
    assert!(rules_fired.contains(&"eld.labiovelar.gw"));
    assert!(rules_fired.contains(&"eld.ng"));
}
