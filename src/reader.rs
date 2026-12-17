//! Runic reader turning Unicode runes into transliteration, rune keys, and ranked candidates.

use std::collections::{BTreeMap, BTreeSet};

use unicode_normalization::UnicodeNormalization;

use crate::Alphabet;
use crate::error::{AlphabetError, Span};
use crate::model::{
    Boundary, LetterDef, Manner, OrthographyProfile, PhonologyProfile, Place, RuleAction, RuleDef,
    RuleMode, RuleStage, ScriptFile, SegmentLength, SegmentPattern, SegmentReplacement, SoundClass,
    SoundDef, YesNo,
};
use crate::rules::{RuleLookup, SegmentKind, apply_rules, matches_pattern, segment_from_sound_def};
use crate::runekey::RuneKey;
use crate::translit::{ScriptCharTarget, ScriptTransliterator};
use crate::writer::{PairingRef, Warning, WarningKind};

/// Maximum number of space/separator-delimited runic words accepted by [`Alphabet::read`].
pub(crate) const MAX_READ_WORDS: usize = 16;

/// Maximum number of runic characters in a single word accepted by [`Alphabet::read`].
pub(crate) const MAX_RUNES_PER_WORD: usize = 64;

/// Maximum total input characters accepted by [`Alphabet::read`].
pub(crate) const MAX_READ_INPUT_CHARS: usize = MAX_READ_WORDS * (MAX_RUNES_PER_WORD + 4);

/// Maximum number of candidates returned per word by [`Alphabet::read`].
pub(crate) const MAX_CANDIDATES_LIMIT: u8 = 50;

/// Maximum number of distinct candidate spellings expanded per word when a lexicon is provided.
pub(crate) const MAX_EXPANSION_CANDIDATES: usize = 1_000;

/// Total safety bound on DFS search nodes per word across budgets and modes.
const MAX_TOTAL_SEARCH_NODES_PER_WORD: usize = 50_000;

/// Maximum number of forward write-back checks permitted per word when a lexicon is provided.
const MAX_WRITE_BACK_CHECKS_PER_WORD: usize = 1_800;

/// Maximum number of forward write-back checks permitted per word when no lexicon is provided.
const MAX_WRITE_BACK_CHECKS_NO_LEXICON: usize = 250;

/// Maximum number of unexpanded `Lexicon::known` hits verified per word.
const MAX_EXTRA_LEXICON_HITS: usize = 64;

const SCORE_BASE_INSCRIPTION: u32 = 4_000_000;
const SCORE_BASE_LEMMA: u32 = 3_000_000;
const SCORE_BASE_FORM: u32 = 2_000_000;
const SCORE_BASE_KNOWN: u32 = 1_000_000;
const SCORE_BASE_UNKNOWN: u32 = 100_000;
const MAX_DISPLAY_WEIGHT: u32 = 900_000;

/// Input options for [`Alphabet::read`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadRequest<'a> {
    /// Runic input text (Unicode runes, optional script separators or ASCII spaces).
    pub runes: &'a str,
    /// Optional pairing identifier (`None` runs script transliteration only).
    pub pairing: Option<&'a str>,
    /// Maximum number of ranked candidates per word (`1..=50`, default `20`).
    pub max_candidates: u8,
}

impl<'a> ReadRequest<'a> {
    /// Creates a read request with `max_candidates = 20`.
    pub const fn new(runes: &'a str, pairing: Option<&'a str>) -> Self {
        Self {
            runes,
            pairing,
            max_candidates: 20,
        }
    }
}

/// Kind of entry returned by a [`Lexicon`] lookup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HitKind {
    /// Exact recorded runic inscription reading.
    InscriptionReading,
    /// Dictionary headword lemma.
    Lemma,
    /// Inflected word form.
    Form,
}

/// Match record returned by [`Lexicon`] queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexiconHit {
    /// Candidate spelling text in the lexicon's language notation.
    pub candidate: String,
    /// Stable entry identifier in the lexicon.
    pub entry_id: String,
    /// Optional gloss or grammatical summary.
    pub detail: Option<String>,
    /// Entry classification (`InscriptionReading`, `Lemma`, or `Form`).
    pub kind: HitKind,
    /// Non-negative integer frequency or likelihood weight (higher means more likely).
    pub weight: u32,
}

/// Provenance classification determining primary candidate rank.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CandidateSource {
    /// Exact hit from [`Lexicon::by_rune_key`].
    RuneKey(HitKind),
    /// Expanded candidate confirmed via [`Lexicon::known`].
    Known,
    /// Expanded candidate without a lexicon match (or read with `lexicon = None`).
    Unknown,
}

/// Ranked candidate reading produced for a single runic word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// Candidate spelling in the pairing's canonical phonology notation (normalised without
    /// leading `*`).
    pub text: String,
    /// Optional matched lexicon entry identifier.
    pub entry_id: Option<String>,
    /// Optional gloss or grammatical detail from the lexicon.
    pub detail: Option<String>,
    /// Provenance tier used for primary ranking.
    pub source: CandidateSource,
    /// Deterministic non-negative integer display score.
    pub score: u32,
    /// Rule IDs whose inversions were applied to reach this candidate.
    pub assumptions: Vec<String>,
}

/// Caller-implemented lexicon lookup interface used to verify and rank candidates.
///
/// Implementations must be pure in memory with no engine-side I/O assumptions.
/// Both methods should return matching entries with their dictionary `candidate` text; for
/// `known`, candidate strings are folded via NFC case-folding, optional leading `*` stripping, and
/// phonology normalisation (falling back to write-back verification for folded equivalents).
pub trait Lexicon {
    /// Exact hits for a rune key built with the same orthography major version.
    fn by_rune_key(&self, key: &RuneKey) -> Vec<LexiconHit>;

    /// Which candidate spellings exist in `language`, folded the way the dictionary folds them.
    fn known(&self, language: &str, candidates: &[&str]) -> Vec<LexiconHit>;
}

/// Reading output for a single word split at spaces and script separators.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordReading {
    /// Slice of caller runes belonging to this word.
    pub runes: String,
    /// Standard Latin transliteration of this word (variant runes mapped to base letters).
    pub transliteration: String,
    /// Canonical rune key (`<orthography>@<major>:<transliteration>`).
    pub rune_key: RuneKey,
    /// Ranked candidate spellings for this word, capped at `ReadRequest::max_candidates`.
    pub candidates: Vec<Candidate>,
    /// Whether candidate expansion or ranking truncated the full candidate set.
    pub truncated: bool,
}

/// Complete output produced by [`Alphabet::read`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reading {
    /// Standard Latin transliteration of the full runic input.
    pub transliteration: String,
    /// Per-word candidate readings (empty when `ReadRequest::pairing` is `None`).
    pub words: Vec<WordReading>,
    /// Non-fatal warnings (disputed letters and period attestation gaps).
    pub warnings: Vec<Warning>,
    /// Resolved pairing and profile versions, if a pairing was supplied.
    pub pairing: Option<PairingRef>,
    /// Content version of the loaded rule pack.
    pub rule_pack_version: String,
}

/// Parsed single runic word with original and canonical primary characters.
struct ParsedWord<'a> {
    runes: String,
    canonical_runes: String,
    transliteration: String,
    letters: Vec<(&'a LetterDef, Span)>,
}

/// Executes the full runic reading pipeline for `req` against `alphabet`.
pub(crate) fn read(
    alphabet: &Alphabet,
    req: &ReadRequest<'_>,
    lexicon: Option<&dyn Lexicon>,
) -> Result<Reading, AlphabetError> {
    if req.max_candidates == 0 || req.max_candidates > MAX_CANDIDATES_LIMIT {
        return Err(AlphabetError::InputTooLong {
            field: "max_candidates".to_owned(),
            limit: usize::from(MAX_CANDIDATES_LIMIT),
        });
    }

    if req.runes.chars().count() > MAX_READ_INPUT_CHARS {
        return Err(AlphabetError::InputTooLong {
            field: "runes".to_owned(),
            limit: MAX_READ_INPUT_CHARS,
        });
    }

    let Some(pairing_id) = req.pairing else {
        let script = resolve_default_script(alphabet, req.runes)?;
        let transliterator = alphabet.transliterator(&script.id)?;
        let (full_tr, parsed_words) = parse_runic_words(req.runes, script, transliterator)?;
        let warnings = collect_read_warnings(&parsed_words, None);
        return Ok(Reading {
            transliteration: full_tr,
            words: Vec::new(),
            warnings,
            pairing: None,
            rule_pack_version: alphabet.rule_pack_version().to_owned(),
        });
    };

    let pairing = alphabet
        .pairings()
        .iter()
        .find(|p| p.id == pairing_id)
        .ok_or_else(|| AlphabetError::UnknownPairing {
            id: pairing_id.to_owned(),
        })?;
    let phon = alphabet
        .phonology_profiles()
        .iter()
        .find(|p| p.id == pairing.phonology.id)
        .ok_or_else(|| AlphabetError::RulePack {
            detail: format!("unknown phonology profile '{}'", pairing.phonology.id),
        })?;
    let ortho = alphabet
        .orthography_profiles()
        .iter()
        .find(|o| o.id == pairing.orthography.id)
        .ok_or_else(|| AlphabetError::RulePack {
            detail: format!("unknown orthography profile '{}'", pairing.orthography.id),
        })?;
    let script = alphabet
        .payload()
        .scripts
        .iter()
        .find(|s| s.id == ortho.script)
        .ok_or_else(|| AlphabetError::UnknownScript {
            id: ortho.script.clone(),
        })?;
    let transliterator = alphabet.transliterator(&script.id)?;

    let (full_tr, parsed_words) = parse_runic_words(req.runes, script, transliterator)?;
    let warnings = collect_read_warnings(&parsed_words, Some(ortho));
    let major = ortho.version.split('.').next().unwrap_or("1");
    let inverter = Inverter::new(alphabet, script, alphabet.sounds(), phon, ortho);

    let (expansion_cap, write_cap) = if lexicon.is_some() {
        (MAX_EXPANSION_CANDIDATES, MAX_WRITE_BACK_CHECKS_PER_WORD)
    } else {
        (
            usize::from(req.max_candidates).saturating_mul(2).max(80),
            MAX_WRITE_BACK_CHECKS_NO_LEXICON,
        )
    };

    let mut words = Vec::with_capacity(parsed_words.len());
    for parsed in parsed_words {
        let rune_key = RuneKey::from_parts(&ortho.id, major, &parsed.transliteration);
        let letter_refs: Vec<&LetterDef> = parsed.letters.iter().map(|(def, _)| *def).collect();

        let (expanded, expansion_truncated) = inverter.expand_word(
            &letter_refs,
            &parsed.canonical_runes,
            expansion_cap,
            write_cap,
        );
        let (candidates, cap_truncated) = rank_word_candidates(
            &inverter,
            &letter_refs,
            &rune_key,
            &parsed.canonical_runes,
            &expanded,
            lexicon,
            usize::from(req.max_candidates),
        );

        words.push(WordReading {
            runes: parsed.runes,
            transliteration: parsed.transliteration,
            rune_key,
            candidates,
            truncated: expansion_truncated || cap_truncated,
        });
    }

    Ok(Reading {
        transliteration: full_tr,
        words,
        warnings,
        pairing: Some(PairingRef {
            id: pairing.id.clone(),
            phonology: pairing.phonology.clone(),
            orthography: pairing.orthography.clone(),
            transliteration: pairing.transliteration.clone(),
        }),
        rule_pack_version: alphabet.rule_pack_version().to_owned(),
    })
}

fn resolve_default_script<'a>(
    alphabet: &'a Alphabet,
    runes: &str,
) -> Result<&'a ScriptFile, AlphabetError> {
    let scripts = &alphabet.payload().scripts;
    if scripts.len() == 1 {
        return Ok(&scripts[0]);
    }
    let translits: Vec<(&ScriptFile, &ScriptTransliterator)> = scripts
        .iter()
        .filter_map(|s| alphabet.transliterator(&s.id).ok().map(|tr| (s, tr)))
        .collect();
    for (script, tr) in &translits {
        if runes.chars().all(|ch| tr.char_target(ch).is_some()) {
            return Ok(script);
        }
    }
    for (start, ch) in runes.char_indices() {
        if !translits.iter().any(|(_, tr)| tr.char_target(ch).is_some()) {
            return Err(AlphabetError::UnknownCharacter {
                character: ch,
                span: Span::new(start, start + ch.len_utf8()),
            });
        }
    }
    if let Some((_, first_tr)) = translits.first() {
        for (start, ch) in runes.char_indices() {
            if first_tr.char_target(ch).is_none() {
                return Err(AlphabetError::UnknownCharacter {
                    character: ch,
                    span: Span::new(start, start + ch.len_utf8()),
                });
            }
        }
    }
    Err(AlphabetError::EmptyInput)
}

fn parse_runic_words<'a>(
    input: &str,
    script: &'a ScriptFile,
    transliterator: &ScriptTransliterator,
) -> Result<(String, Vec<ParsedWord<'a>>), AlphabetError> {
    let letter_by_id: BTreeMap<&str, &'a LetterDef> =
        script.letter.iter().map(|l| (l.id.as_str(), l)).collect();

    let mut full_tr = String::with_capacity(input.len());
    let mut words = Vec::new();
    let mut cur_runes = String::new();
    let mut cur_canonical = String::new();
    let mut cur_tr = String::new();
    let mut cur_letters: Vec<(&'a LetterDef, Span)> = Vec::new();

    for (start, ch) in input.char_indices() {
        let span = Span::new(start, start + ch.len_utf8());
        let Some(target) = transliterator.char_target(ch) else {
            return Err(AlphabetError::UnknownCharacter {
                character: ch,
                span,
            });
        };

        match target {
            ScriptCharTarget::Separator { output } => {
                full_tr.push_str(output);
                if !cur_letters.is_empty() {
                    if cur_letters.len() > MAX_RUNES_PER_WORD {
                        return Err(AlphabetError::InputTooLong {
                            field: "word".to_owned(),
                            limit: MAX_RUNES_PER_WORD,
                        });
                    }
                    words.push(ParsedWord {
                        runes: std::mem::take(&mut cur_runes),
                        canonical_runes: std::mem::take(&mut cur_canonical),
                        transliteration: std::mem::take(&mut cur_tr),
                        letters: std::mem::take(&mut cur_letters),
                    });
                    if words.len() > MAX_READ_WORDS {
                        return Err(AlphabetError::InputTooLong {
                            field: "words".to_owned(),
                            limit: MAX_READ_WORDS,
                        });
                    }
                }
            }
            ScriptCharTarget::Letter {
                id,
                primary_char,
                output,
            } => {
                full_tr.push_str(output);
                let def = letter_by_id.get(id.as_str()).copied().ok_or_else(|| {
                    AlphabetError::RulePack {
                        detail: format!("unknown letter '{id}' in script '{}'", script.id),
                    }
                })?;
                cur_runes.push(ch);
                cur_canonical.push(*primary_char);
                cur_tr.push_str(output);
                cur_letters.push((def, span));
                if cur_letters.len() > MAX_RUNES_PER_WORD {
                    return Err(AlphabetError::InputTooLong {
                        field: "word".to_owned(),
                        limit: MAX_RUNES_PER_WORD,
                    });
                }
            }
        }
    }

    if !cur_letters.is_empty() {
        words.push(ParsedWord {
            runes: cur_runes,
            canonical_runes: cur_canonical,
            transliteration: cur_tr,
            letters: cur_letters,
        });
        if words.len() > MAX_READ_WORDS {
            return Err(AlphabetError::InputTooLong {
                field: "words".to_owned(),
                limit: MAX_READ_WORDS,
            });
        }
    }

    if words.is_empty() {
        return Err(AlphabetError::EmptyInput);
    }

    Ok((full_tr, words))
}

fn collect_read_warnings(
    words: &[ParsedWord<'_>],
    ortho: Option<&OrthographyProfile>,
) -> Vec<Warning> {
    let mut warnings = Vec::new();
    let mut warned_unattested = BTreeSet::new();
    let mut warned_disputed = BTreeSet::new();

    for word in words {
        for (def, span) in &word.letters {
            if let Some(profile) = ortho
                && let Some(first_year) = def.first_attested
                && first_year > profile.period.from
                && warned_unattested.insert(def.id.as_str())
            {
                warnings.push(Warning {
                    kind: WarningKind::UnattestedInPeriod,
                    message: format!(
                        "Letter '{}' (first attested ~{first_year}) is not attested across the full '{}' period ({}..={}).",
                        def.id, profile.id, profile.period.from, profile.period.to
                    ),
                    subject: Some(def.id.clone()),
                    span: Some(*span),
                });
            }
            if def.disputed && warned_disputed.insert(def.id.as_str()) {
                warnings.push(Warning {
                    kind: WarningKind::DisputedSoundValue,
                    message: format!("Letter '{}' has a disputed historical sound value.", def.id),
                    subject: Some(def.id.clone()),
                    span: Some(*span),
                });
            }
        }
    }

    warnings
}

struct ExpandedCandidate {
    text: String,
    prior_cost: usize,
    assumptions: Vec<String>,
}
#[derive(Debug, Clone)]
struct PositionChoice<'a> {
    consume_letters: usize,
    notation: String,
    cost: usize,
    assumptions: Vec<String>,
    first_consonant_sound: Option<&'a str>,
    last_consonant_sound: Option<&'a str>,
    starts_with_omitted_nasal: bool,
    starts_with_velar_stop: bool,
}

#[derive(Debug, Clone)]
struct SlotOption<'a> {
    notation: String,
    cost: usize,
    assumptions: Vec<String>,
    first_cons: Option<&'a str>,
    last_cons: Option<&'a str>,
    omitted_nasal: bool,
}

#[derive(Debug, Clone)]
struct ChoiceMeta<'a> {
    cost: usize,
    assumptions: Vec<String>,
    first_cons: Option<&'a str>,
    last_cons: Option<&'a str>,
    starts_with_omitted_nasal: bool,
    starts_with_velar_stop: bool,
}

#[derive(Debug, Clone)]
struct InvSound {
    id: String,
    length: SegmentLength,
    nasal: YesNo,
    assumptions: Vec<String>,
}

struct Inverter<'a> {
    alphabet: &'a Alphabet,
    sounds_by_id: BTreeMap<&'a str, &'a SoundDef>,
    all_sounds: &'a [SoundDef],
    ortho: &'a OrthographyProfile,
    phon: &'a PhonologyProfile,
    lookup: RuleLookup<'a>,
    letter_chars: BTreeMap<&'a str, &'a str>,
    empty_toggles: BTreeSet<&'a str>,
    notations: BTreeMap<(&'a str, SegmentLength, YesNo), &'a str>,
    base_notations: BTreeMap<&'a str, &'a str>,
    proposed_notations: BTreeSet<&'a str>,
}

impl<'a> Inverter<'a> {
    fn new(
        alphabet: &'a Alphabet,
        script: &'a ScriptFile,
        all_sounds: &'a [SoundDef],
        phon: &'a PhonologyProfile,
        ortho: &'a OrthographyProfile,
    ) -> Self {
        let sounds_by_id: BTreeMap<&str, &SoundDef> =
            all_sounds.iter().map(|s| (s.id.as_str(), s)).collect();
        let lookup = RuleLookup::with_script(all_sounds, script);
        let letter_chars: BTreeMap<&str, &str> = script
            .letter
            .iter()
            .filter_map(|l| l.char.as_deref().map(|ch| (l.id.as_str(), ch)))
            .collect();
        let mut notations: BTreeMap<(&str, SegmentLength, YesNo), &str> = BTreeMap::new();
        let mut base_notations: BTreeMap<&str, &str> = BTreeMap::new();
        let mut proposed_notations: BTreeSet<&str> = BTreeSet::new();

        for seg in &phon.segment {
            if seg.proposed {
                proposed_notations.insert(seg.notation.as_str());
            }
            if let Some(sdef) = sounds_by_id.get(seg.sound.as_str()).copied() {
                let len = seg
                    .features
                    .as_ref()
                    .and_then(|f| f.length)
                    .or(sdef.length)
                    .unwrap_or(SegmentLength::Short);
                let nasal = seg
                    .features
                    .as_ref()
                    .and_then(|f| f.nasal)
                    .or(sdef.nasal)
                    .unwrap_or(YesNo::No);
                notations
                    .entry((sdef.id.as_str(), len, nasal))
                    .or_insert(seg.notation.as_str());
                if !seg.proposed {
                    base_notations
                        .entry(sdef.id.as_str())
                        .or_insert(seg.notation.as_str());
                }
            }
        }
        for seg in &phon.segment {
            if sounds_by_id.contains_key(seg.sound.as_str()) {
                base_notations
                    .entry(seg.sound.as_str())
                    .or_insert(seg.notation.as_str());
            }
        }

        Self {
            alphabet,
            sounds_by_id,
            all_sounds,
            ortho,
            phon,
            lookup,
            letter_chars,
            empty_toggles: BTreeSet::new(),
            notations,
            base_notations,
            proposed_notations,
        }
    }

    fn toggled_ids_from_disabled(&self, disabled_rules: &BTreeSet<&'a str>) -> BTreeSet<&'a str> {
        let mut toggled = BTreeSet::new();
        for rule in &self.ortho.rule {
            match rule.mode {
                RuleMode::Default if disabled_rules.contains(rule.id.as_str()) => {
                    toggled.insert(rule.id.as_str());
                }
                RuleMode::Variant if !disabled_rules.contains(rule.id.as_str()) => {
                    toggled.insert(rule.id.as_str());
                }
                _ => {}
            }
        }
        toggled
    }

    fn writes_back_fast_for_toggles(
        &self,
        candidate_text: &str,
        toggled_ids: &BTreeSet<&str>,
        canonical_runes: &str,
    ) -> bool {
        let Ok(segments) = self
            .alphabet
            .segment_canonical_only(&self.phon.id, candidate_text)
        else {
            return false;
        };
        let Ok((phon_segs, _)) = apply_rules(
            &self.phon.rule,
            segments,
            &self.lookup,
            &self.empty_toggles,
            false,
        ) else {
            return false;
        };
        let Ok((ortho_segs, _)) = apply_rules(
            &self.ortho.rule,
            phon_segs,
            &self.lookup,
            toggled_ids,
            false,
        ) else {
            return false;
        };
        let mut out = String::with_capacity(canonical_runes.len());
        for seg in &ortho_segs {
            match &seg.kind {
                SegmentKind::Letter { id } => {
                    let Some(ch) = self.letter_chars.get(id.as_str()) else {
                        return false;
                    };
                    out.push_str(ch);
                }
                SegmentKind::Boundary(Boundary::Element) => {}
                SegmentKind::Boundary(Boundary::Word)
                | SegmentKind::Separator(_)
                | SegmentKind::Sound { .. } => return false,
            }
        }
        out == canonical_runes
    }

    fn verify_and_score_unexpanded(
        &self,
        candidate_text: &str,
        letters: &[&'a LetterDef],
        canonical_runes: &str,
    ) -> Option<(usize, Vec<String>)> {
        let segmented = self
            .alphabet
            .normalise_and_segment(&self.phon.id, candidate_text)
            .ok()?;
        let (phon_segs, phon_trace) = apply_rules(
            &self.phon.rule,
            segmented.segments,
            &self.lookup,
            &self.empty_toggles,
            true,
        )
        .ok()?;

        let mut toggle_candidates = vec![BTreeSet::new()];
        for disabled in self.consistent_disabled_rule_sets(letters) {
            let t = self.toggled_ids_from_disabled(&disabled);
            if !toggle_candidates.contains(&t) {
                toggle_candidates.push(t);
            }
        }

        for toggled_ids in &toggle_candidates {
            let Ok((ortho_segs, ortho_trace)) = apply_rules(
                &self.ortho.rule,
                phon_segs.clone(),
                &self.lookup,
                toggled_ids,
                true,
            ) else {
                continue;
            };
            let mut out = String::with_capacity(canonical_runes.len());
            let mut ok = true;
            for seg in &ortho_segs {
                match &seg.kind {
                    SegmentKind::Letter { id } => {
                        if let Some(ch) = self.letter_chars.get(id.as_str()) {
                            out.push_str(ch);
                        } else {
                            ok = false;
                            break;
                        }
                    }
                    SegmentKind::Boundary(Boundary::Element) => {}
                    SegmentKind::Boundary(Boundary::Word)
                    | SegmentKind::Separator(_)
                    | SegmentKind::Sound { .. } => {
                        ok = false;
                        break;
                    }
                }
            }
            if ok && out == canonical_runes {
                let mut assumps = Vec::new();
                let mut prior = 0usize;
                let mut saw_gem = false;
                for step in phon_trace.iter().chain(ortho_trace.iter()) {
                    if step.rule == "eld.letters"
                        || step.rule == "eld.diphthong"
                        || step.rule == "eld.separator"
                        || step.rule.starts_with("eld.labiovelar.")
                    {
                        continue;
                    }
                    if !assumps.contains(&step.rule) {
                        assumps.push(step.rule.clone());
                    }
                    if step.rule == "eld.geminate" || step.rule == "gem.gemination" {
                        if !saw_gem {
                            prior += 1;
                            saw_gem = true;
                        }
                    } else {
                        prior += 1;
                    }
                }
                for step in &segmented.trace {
                    if step.proposed {
                        prior += 3;
                    }
                }
                for ch in segmented.normalised_text.chars() {
                    let mut buf = [0u8; 4];
                    let s = ch.encode_utf8(&mut buf);
                    if self.proposed_notations.contains(s) {
                        prior += 3;
                    }
                }
                return Some((prior.max(1), assumps));
            }
        }
        None
    }

    fn expand_word(
        &self,
        letters: &[&'a LetterDef],
        canonical_runes: &str,
        expansion_cap: usize,
        write_cap: usize,
    ) -> (Vec<ExpandedCandidate>, bool) {
        let disabled_sets = self.consistent_disabled_rule_sets(letters);
        let mut best_by_text: BTreeMap<String, ExpandedCandidate> = BTreeMap::new();
        let mut truncated = false;
        let mode_count = disabled_sets.len().max(1);
        let per_mode_nodes = (MAX_TOTAL_SEARCH_NODES_PER_WORD / mode_count).max(5_000);
        let per_mode_writes = (write_cap / mode_count).max(200);

        for disabled in &disabled_sets {
            let toggled_ids = self.toggled_ids_from_disabled(disabled);
            let (mode_cands, mode_trunc) = self.expand_word_for_mode(
                letters,
                canonical_runes,
                disabled,
                &toggled_ids,
                expansion_cap,
                per_mode_nodes,
                per_mode_writes,
            );
            if mode_trunc {
                truncated = true;
            }
            for cand in mode_cands {
                match best_by_text.get(&cand.text) {
                    Some(prev) if prev.prior_cost <= cand.prior_cost => {}
                    _ => {
                        best_by_text.insert(cand.text.clone(), cand);
                    }
                }
            }
        }

        let mut ordered: Vec<ExpandedCandidate> = best_by_text.into_values().collect();
        ordered.sort_by(|a, b| {
            a.prior_cost
                .cmp(&b.prior_cost)
                .then_with(|| a.text.cmp(&b.text))
        });
        if ordered.len() > expansion_cap {
            ordered.truncate(expansion_cap);
            truncated = true;
        }
        (ordered, truncated)
    }

    #[allow(clippy::too_many_arguments)]
    fn expand_word_for_mode(
        &self,
        letters: &[&'a LetterDef],
        canonical_runes: &str,
        disabled_rules: &BTreeSet<&str>,
        toggled_ids: &BTreeSet<&str>,
        expansion_cap: usize,
        node_budget: usize,
        write_budget: usize,
    ) -> (Vec<ExpandedCandidate>, bool) {
        let n = letters.len();
        let mut choices_by_pos: Vec<Vec<PositionChoice<'a>>> = Vec::with_capacity(n);
        for pos in 0..n {
            choices_by_pos.push(self.choices_at(letters, pos, disabled_rules));
        }

        let mut min_cost_suffix = vec![usize::MAX / 2; n + 1];
        min_cost_suffix[n] = 0;
        for pos in (0..n).rev() {
            let mut best = usize::MAX / 2;
            for ch in &choices_by_pos[pos] {
                if pos + ch.consume_letters <= n {
                    let cand = ch
                        .cost
                        .saturating_add(min_cost_suffix[pos + ch.consume_letters]);
                    if cand < best {
                        best = cand;
                    }
                }
            }
            min_cost_suffix[pos] = best;
        }

        let min_total = min_cost_suffix[0];
        if min_total >= usize::MAX / 4 {
            return (Vec::new(), false);
        }

        let max_budget = min_total.saturating_add(16);
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut mode_write_cache: BTreeMap<String, bool> = BTreeMap::new();
        let mut ordered: Vec<ExpandedCandidate> = Vec::new();
        let mut truncated = false;
        let mut nodes_left = node_budget;
        let mut write_checks_left = write_budget;
        let eld_ng_active = !toggled_ids.contains("eld.ng");

        let mut cur_text = String::new();
        let mut cur_assumptions: Vec<String> = Vec::new();

        for budget in min_total..=max_budget {
            self.dfs_expand(
                0,
                budget,
                budget,
                None,
                letters,
                canonical_runes,
                toggled_ids,
                eld_ng_active,
                expansion_cap,
                &choices_by_pos,
                &min_cost_suffix,
                &mut cur_text,
                &mut cur_assumptions,
                &mut seen,
                &mut mode_write_cache,
                &mut ordered,
                &mut nodes_left,
                &mut write_checks_left,
                &mut truncated,
            );
            if ordered.len() >= expansion_cap || truncated {
                break;
            }
        }

        (ordered, truncated)
    }

    /// Chooses consistent `(default, variant)` orthography rule sets for the entire word so a
    /// candidate never mixes default and variant modes of the same rule inside one word.
    fn consistent_disabled_rule_sets(&self, letters: &[&'a LetterDef]) -> Vec<BTreeSet<&'a str>> {
        let mut disabled: BTreeSet<&'a str> = BTreeSet::new();

        // Collect all `(default_id, variant_rules)` pairs declared in `ortho.rule`.
        let mut pairs: BTreeMap<&'a str, Vec<&'a RuleDef>> = BTreeMap::new();
        for rule in &self.ortho.rule {
            if rule.mode == RuleMode::Variant
                && let Some(def_id) = rule.replaces.as_deref()
            {
                pairs.entry(def_id).or_default().push(rule);
            }
        }

        let mut ambiguous_pairs: Vec<(&'a str, &'a RuleDef)> = Vec::new();

        for (def_id, variants) in pairs {
            let Some(def_rule) = self.ortho.rule.iter().find(|r| r.id == def_id) else {
                continue;
            };
            // 1. Delete/Written pairs (such as `eld.nasal-stop` vs `eld.nasal-stop-written`).
            if matches!(def_rule.action, RuleAction::Delete)
                && let (Some(pat_m), Some(pat_r)) =
                    (def_rule.r#match.first(), def_rule.right.first())
            {
                let has_explicit_written = letters.windows(2).any(|pair| {
                    self.letter_matches_non_velar_stop_pair(pair[0], pair[1], pat_m, pat_r)
                });
                if has_explicit_written {
                    disabled.insert(def_id);
                } else {
                    for v in variants {
                        disabled.insert(v.id.as_str());
                    }
                }
                continue;
            }

            // 2. Letter-replacement pairs (such as `eld.e2-eihwaz` on `ᛇ`, `eld.ng-split` on `ᚾᚷ`).
            if variants.len() == 1
                && let RuleAction::Replace(SegmentReplacement::Letters(v_lets)) =
                    &variants[0].action
            {
                let v = variants[0];
                let triggers_unique_letter = v_lets
                    .iter()
                    .any(|lid| letters.iter().any(|l| l.id == *lid && l.sounds.is_empty()));
                if triggers_unique_letter {
                    disabled.insert(def_id);
                    continue;
                }

                // Variant letter overlaps the general table (such as `elder.naudiz` for `eld.ng-split`).
                let matches_velar_seq = letters.windows(2).any(|pair| {
                    v_lets.len() == 1 && pair[0].id == v_lets[0] && self.has_velar_sound(pair[1])
                });
                let has_default_letter =
                    if let RuleAction::Replace(SegmentReplacement::Letters(d_lets)) =
                        &def_rule.action
                    {
                        letters.iter().any(|l| d_lets.contains(&l.id))
                    } else {
                        false
                    };
                if matches_velar_seq && !has_default_letter {
                    ambiguous_pairs.push((def_id, v));
                } else {
                    disabled.insert(v.id.as_str());
                }
                continue;
            }

            for v in variants {
                disabled.insert(v.id.as_str());
            }
        }

        if ambiguous_pairs.is_empty() {
            return vec![disabled];
        }

        let mut out = Vec::with_capacity(1 << ambiguous_pairs.len().min(4));
        for mask in 0..(1usize << ambiguous_pairs.len().min(4)) {
            let mut set = disabled.clone();
            for (idx, (def_id, v)) in ambiguous_pairs.iter().enumerate() {
                if (mask & (1 << idx)) == 0 {
                    set.insert(v.id.as_str());
                } else {
                    set.insert(*def_id);
                }
            }
            out.push(set);
        }
        out
    }

    fn letter_matches_non_velar_stop_pair(
        &self,
        left: &LetterDef,
        right: &LetterDef,
        pat_m: &SegmentPattern,
        pat_r: &SegmentPattern,
    ) -> bool {
        let left_ok = left.sounds.iter().any(|sid| {
            self.sounds_by_id.get(sid.as_str()).is_some_and(|sdef| {
                let seg = segment_from_sound_def(sdef);
                matches_pattern(pat_m, &seg, &[])
            })
        });
        let right_ok = right.sounds.iter().any(|sid| {
            self.sounds_by_id.get(sid.as_str()).is_some_and(|sdef| {
                let seg = segment_from_sound_def(sdef);
                matches_pattern(pat_r, &seg, &[])
                    && !matches!(sdef.place, Some(Place::Velar | Place::Labiovelar))
            })
        });
        left_ok && right_ok
    }

    fn has_velar_sound(&self, letter: &LetterDef) -> bool {
        letter.sounds.iter().any(|sid| {
            self.sounds_by_id
                .get(sid.as_str())
                .is_some_and(|s| matches!(s.place, Some(Place::Velar | Place::Labiovelar)))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn dfs_expand(
        &self,
        pos: usize,
        total_budget: usize,
        rem_budget: usize,
        prev_last_cons: Option<&str>,
        letters: &[&'a LetterDef],
        canonical_runes: &str,
        toggled_ids: &BTreeSet<&str>,
        eld_ng_active: bool,
        expansion_cap: usize,
        choices_by_pos: &[Vec<PositionChoice<'a>>],
        min_cost_suffix: &[usize],
        cur_text: &mut String,
        cur_assumptions: &mut Vec<String>,
        seen: &mut BTreeSet<String>,
        write_cache: &mut BTreeMap<String, bool>,
        ordered: &mut Vec<ExpandedCandidate>,
        nodes_left: &mut usize,
        write_checks_left: &mut usize,
        truncated: &mut bool,
    ) {
        if ordered.len() >= expansion_cap || *nodes_left == 0 || *write_checks_left == 0 {
            *truncated = true;
            return;
        }
        *nodes_left -= 1;

        if rem_budget < min_cost_suffix[pos] {
            return;
        }

        if pos == choices_by_pos.len() {
            if rem_budget == 0 && !seen.contains(cur_text.as_str()) {
                let writes_back = if let Some(&cached) = write_cache.get(cur_text.as_str()) {
                    cached
                } else {
                    if *write_checks_left == 0 {
                        *truncated = true;
                        return;
                    }
                    *write_checks_left -= 1;
                    let ok =
                        self.writes_back_fast_for_toggles(cur_text, toggled_ids, canonical_runes);
                    write_cache.insert(cur_text.clone(), ok);
                    ok
                };
                if writes_back {
                    seen.insert(cur_text.clone());
                    let mut deduped = Vec::new();
                    let mut uniq = BTreeSet::new();
                    for a in cur_assumptions.iter() {
                        if uniq.insert(a.as_str()) {
                            deduped.push(a.clone());
                        }
                    }
                    ordered.push(ExpandedCandidate {
                        text: cur_text.clone(),
                        prior_cost: total_budget,
                        assumptions: deduped,
                    });
                    if ordered.len() >= expansion_cap {
                        *truncated = true;
                    }
                }
            }
            return;
        }

        let prev_char = cur_text.chars().next_back();

        for choice in &choices_by_pos[pos] {
            if choice.cost > rem_budget {
                continue;
            }
            let next_pos = pos + choice.consume_letters;
            if next_pos > choices_by_pos.len() {
                continue;
            }
            let next_rem = rem_budget - choice.cost;
            if next_rem < min_cost_suffix[next_pos] {
                continue;
            }
            // O(1) prefix pruning for transitions that phonology or orthography always collapses.
            if prev_last_cons.is_some() && prev_last_cons == choice.first_consonant_sound {
                continue;
            }
            if choice.starts_with_omitted_nasal && matches!(prev_char, Some('n' | 'm' | 'ŋ')) {
                continue;
            }
            if eld_ng_active
                && pos > 0
                && letters[pos - 1].id == "elder.naudiz"
                && prev_char == Some('n')
                && choice.starts_with_velar_stop
            {
                continue;
            }

            let text_len = cur_text.len();
            let assump_len = cur_assumptions.len();
            cur_text.push_str(&choice.notation);
            cur_assumptions.extend(choice.assumptions.iter().cloned());

            self.dfs_expand(
                next_pos,
                total_budget,
                next_rem,
                choice.last_consonant_sound,
                letters,
                canonical_runes,
                toggled_ids,
                eld_ng_active,
                expansion_cap,
                choices_by_pos,
                min_cost_suffix,
                cur_text,
                cur_assumptions,
                seen,
                write_cache,
                ordered,
                nodes_left,
                write_checks_left,
                truncated,
            );

            cur_text.truncate(text_len);
            cur_assumptions.truncate(assump_len);

            if ordered.len() >= expansion_cap || *truncated {
                return;
            }
        }
    }

    fn choices_at(
        &self,
        letters: &[&'a LetterDef],
        pos: usize,
        disabled_rules: &BTreeSet<&str>,
    ) -> Vec<PositionChoice<'a>> {
        let mut by_key: BTreeMap<(usize, String), ChoiceMeta<'a>> = BTreeMap::new();
        let next_sounds: Vec<&str> = letters
            .get(pos + 1)
            .map(|next| self.direct_sound_ids(next))
            .unwrap_or_default();

        // 1. Collect letter-to-sound-sequence interpretations (letter table + active rules + `read`).
        let mut raw_sequences: Vec<(usize, Vec<InvSound>)> = Vec::new();
        for sid in &letters[pos].sounds {
            if let Some(seg) = self.default_inv_sound(sid, Vec::new()) {
                raw_sequences.push((1, vec![seg]));
            }
        }
        for rule in &self.ortho.rule {
            if matches!(rule.stage, RuleStage::Separator)
                || disabled_rules.contains(rule.id.as_str())
            {
                continue;
            }
            if let RuleAction::Replace(SegmentReplacement::Letters(rep)) = &rule.action
                && !rep.is_empty()
                && pos + rep.len() <= letters.len()
                && rep
                    .iter()
                    .enumerate()
                    .all(|(k, id)| letters[pos + k].id == *id)
            {
                if !rule.read.is_empty() {
                    for exp in &rule.read {
                        let mut seq = Vec::with_capacity(exp.sounds.len());
                        let mut ok = true;
                        for (idx, sid) in exp.sounds.iter().enumerate() {
                            let assump = if idx == 0 {
                                vec![rule.id.clone()]
                            } else {
                                Vec::new()
                            };
                            if let Some(s) = self.default_inv_sound(sid, assump) {
                                seq.push(s);
                            } else {
                                ok = false;
                                break;
                            }
                        }
                        if ok && !seq.is_empty() {
                            raw_sequences.push((rep.len(), seq));
                        }
                    }
                } else if let Some(seq) = self.invert_match_to_sounds(rule) {
                    let all_valid_in_context = seq.len() > 1
                        || !self.proposed_only_without_phon_context(&seq[0].id, &next_sounds);
                    if all_valid_in_context {
                        raw_sequences.push((rep.len(), seq));
                    }
                }
            } else if let RuleAction::Replace(SegmentReplacement::Sounds(rep_sounds)) = &rule.action
                && !rep_sounds.is_empty()
                && pos + rep_sounds.len() <= letters.len()
                && rep_sounds
                    .iter()
                    .enumerate()
                    .all(|(k, sid)| letters[pos + k].sounds.iter().any(|s| s == sid))
                && let Some(mut seq) = self.invert_match_to_sounds(rule)
            {
                if rule.mode == RuleMode::Always {
                    for s in &mut seq {
                        s.assumptions.clear();
                    }
                }
                raw_sequences.push((rep_sounds.len(), seq));
            }
        }

        let prev_is_vowel = pos > 0 && self.is_vowel_letter(letters[pos - 1]);
        let same_as_adjacent = (pos > 0 && letters[pos - 1].id == letters[pos].id)
            || letters
                .get(pos + 1)
                .is_some_and(|n| n.id == letters[pos].id);
        let part_of_labiovelar = self.forms_labiovelar_with_neighbour(letters, pos);
        let allow_direct_double = pos > 0 && !same_as_adjacent && !part_of_labiovelar;
        let post_cons_double_penalty = if prev_is_vowel { 0 } else { 2 };
        let allow_nasal_before = pos > 0;
        let post_cons_nasal_penalty = if prev_is_vowel { 0 } else { 2 };
        let final_syllable = !letters[pos + 1..].iter().any(|l| self.is_vowel_letter(l));
        let in_diphthong = self.is_diphthong_member(letters, pos);

        // 2. For each sound sequence, invert feature + phonology rules per sound slot.
        for (consume_len, seq) in raw_sequences {
            let slot_right: Vec<Vec<&str>> = (0..seq.len())
                .map(|i| {
                    if i + 1 < seq.len() {
                        vec![seq[i + 1].id.as_str()]
                    } else if consume_len == 1 {
                        next_sounds.clone()
                    } else {
                        letters
                            .get(pos + consume_len)
                            .map(|next| self.direct_sound_ids(next))
                            .unwrap_or_default()
                    }
                })
                .collect();

            let first_is_velar_stop = seq.first().is_some_and(|s| {
                self.sounds_by_id.get(s.id.as_str()).is_some_and(|sdef| {
                    sdef.manner == Some(Manner::Stop)
                        && matches!(sdef.place, Some(Place::Velar | Place::Labiovelar))
                })
            });

            let mut expanded_seqs: Vec<SlotOption<'a>> = vec![SlotOption {
                notation: String::new(),
                cost: 0,
                assumptions: Vec::new(),
                first_cons: None,
                last_cons: None,
                omitted_nasal: false,
            }];
            for (slot_idx, base_seg) in seq.iter().enumerate() {
                let slot_opts = self.expand_sound_slot(
                    base_seg,
                    &slot_right[slot_idx],
                    allow_direct_double && slot_idx == 0,
                    post_cons_double_penalty,
                    allow_nasal_before && slot_idx == 0,
                    prev_is_vowel && slot_idx == 0,
                    post_cons_nasal_penalty,
                    final_syllable,
                    in_diphthong,
                    disabled_rules,
                );
                let mut next_expanded =
                    Vec::with_capacity(expanded_seqs.len().saturating_mul(slot_opts.len()));
                for prefix in &expanded_seqs {
                    for opt in &slot_opts {
                        let mut combined_str =
                            String::with_capacity(prefix.notation.len() + opt.notation.len());
                        combined_str.push_str(&prefix.notation);
                        combined_str.push_str(&opt.notation);
                        let mut combined_assumps = prefix.assumptions.clone();
                        let mut base_cost = 0usize;
                        for a in &base_seg.assumptions {
                            if !combined_assumps.contains(a) {
                                combined_assumps.push(a.clone());
                                base_cost += 1;
                            }
                        }
                        for a in &opt.assumptions {
                            if !combined_assumps.contains(a) {
                                combined_assumps.push(a.clone());
                            }
                        }
                        let (first_cons, omitted_nasal) = if slot_idx == 0 {
                            (opt.first_cons, opt.omitted_nasal)
                        } else {
                            (prefix.first_cons, prefix.omitted_nasal)
                        };
                        next_expanded.push(SlotOption {
                            notation: combined_str,
                            cost: prefix
                                .cost
                                .saturating_add(base_cost)
                                .saturating_add(opt.cost),
                            assumptions: combined_assumps,
                            first_cons,
                            last_cons: opt.last_cons,
                            omitted_nasal,
                        });
                    }
                }
                expanded_seqs = next_expanded;
            }

            for item in expanded_seqs {
                let starts_with_velar_stop = first_is_velar_stop && !item.omitted_nasal;
                let key = (consume_len, item.notation);
                match by_key.get(&key) {
                    Some(prev) if prev.cost <= item.cost => {}
                    _ => {
                        by_key.insert(
                            key,
                            ChoiceMeta {
                                cost: item.cost,
                                assumptions: item.assumptions,
                                first_cons: item.first_cons,
                                last_cons: item.last_cons,
                                starts_with_omitted_nasal: item.omitted_nasal,
                                starts_with_velar_stop,
                            },
                        );
                    }
                }
            }
        }

        let mut out: Vec<PositionChoice<'a>> = by_key
            .into_iter()
            .map(|((consume_letters, notation), meta)| PositionChoice {
                consume_letters,
                notation,
                cost: meta.cost,
                assumptions: meta.assumptions,
                first_consonant_sound: meta.first_cons,
                last_consonant_sound: meta.last_cons,
                starts_with_omitted_nasal: meta.starts_with_omitted_nasal,
                starts_with_velar_stop: meta.starts_with_velar_stop,
            })
            .collect();
        out.sort_by(|a, b| {
            a.cost
                .cmp(&b.cost)
                .then_with(|| a.notation.cmp(&b.notation))
                .then_with(|| a.consume_letters.cmp(&b.consume_letters))
        });
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn expand_sound_slot(
        &self,
        base: &InvSound,
        right_sound_ids: &[&str],
        allow_direct_double: bool,
        post_cons_double_penalty: usize,
        allow_nasal_before: bool,
        allow_phon_source_double: bool,
        post_cons_nasal_penalty: usize,
        final_syllable: bool,
        in_diphthong: bool,
        disabled_rules: &BTreeSet<&str>,
    ) -> Vec<SlotOption<'a>> {
        let mut results: BTreeMap<String, SlotOption<'a>> = BTreeMap::new();
        let mut record = |notation: String,
                          step_cost: usize,
                          assumps: Vec<String>,
                          first_cons: Option<&'a str>,
                          last_cons: Option<&'a str>,
                          omitted: bool| match results.get(&notation) {
            Some(prev) if prev.cost <= step_cost => {}
            _ => {
                results.insert(
                    notation.clone(),
                    SlotOption {
                        notation,
                        cost: step_cost,
                        assumptions: assumps,
                        first_cons,
                        last_cons,
                        omitted_nasal: omitted,
                    },
                );
            }
        };

        let Some(sdef) = self.sounds_by_id.get(base.id.as_str()).copied() else {
            return Vec::new();
        };

        if sdef.class == SoundClass::Vowel {
            let can_lengthen = self.vowel_length_rule(&base.id);
            let can_nasalize = self.vowel_nasal_rule();

            for (&(sid, len, nasal), &notation) in &self.notations {
                if sid != base.id {
                    continue;
                }
                let mut assumps = Vec::new();
                let mut extra_cost = 0usize;
                if len != base.length {
                    if let Some(rule_id) = can_lengthen {
                        assumps.push(rule_id.to_owned());
                        if in_diphthong {
                            extra_cost += 1;
                        }
                    } else {
                        continue;
                    }
                }
                if nasal != base.nasal {
                    if nasal == YesNo::Yes {
                        if let Some(rule_id) = can_nasalize {
                            assumps.push(rule_id.to_owned());
                            if !final_syllable && len == SegmentLength::Short {
                                extra_cost += 1;
                            }
                        } else {
                            continue;
                        }
                    } else {
                        continue;
                    }
                }
                let step_cost = assumps.len()
                    + extra_cost
                    + if self.proposed_notations.contains(notation) {
                        3
                    } else {
                        0
                    };
                record(notation.to_owned(), step_cost, assumps, None, None, false);
            }
        } else {
            let gem_ortho = self.consonant_geminate_rule();
            let gem_phon = self.phonology_gemination_rule();
            let has_gem_rules = gem_ortho.is_some() && gem_phon.is_some();

            let mut stem_variants: Vec<(String, usize, Vec<String>, &'a str)> = Vec::new();
            let mut push_stem = |not_str: &str,
                                 base_cost: usize,
                                 base_assumps: Vec<String>,
                                 allow_dbl: bool,
                                 sound_id: &'a str| {
                let prop_cost = if self.proposed_notations.contains(not_str) {
                    3
                } else {
                    0
                };
                stem_variants.push((
                    not_str.to_owned(),
                    prop_cost + base_cost,
                    base_assumps.clone(),
                    sound_id,
                ));
                if allow_dbl && has_gem_rules {
                    let mut doubled = String::with_capacity(not_str.len() * 2);
                    doubled.push_str(not_str);
                    doubled.push_str(not_str);
                    let mut a = Vec::with_capacity(base_assumps.len() + 2);
                    if let Some(id) = gem_ortho {
                        a.push(id.to_owned());
                    }
                    if let Some(id) = gem_phon {
                        a.push(id.to_owned());
                    }
                    a.extend(base_assumps);
                    stem_variants.push((
                        doubled,
                        prop_cost + base_cost + 1 + post_cons_double_penalty,
                        a,
                        sound_id,
                    ));
                }
            };

            if let Some(base_not) = self.base_notations.get(base.id.as_str()).copied() {
                push_stem(
                    base_not,
                    0,
                    Vec::new(),
                    allow_direct_double,
                    sdef.id.as_str(),
                );
            }
            for (src_sid, rule_id) in self.phon_replace_sources(&base.id, right_sound_ids) {
                if let Some(src_not) = self.base_notations.get(src_sid).copied() {
                    push_stem(
                        src_not,
                        1,
                        vec![rule_id.to_owned()],
                        allow_phon_source_double,
                        src_sid,
                    );
                }
            }

            let omitted_nasals = if allow_nasal_before {
                self.omitted_nasals_before(sdef, disabled_rules)
            } else {
                Vec::new()
            };

            for (stem, stem_cost, stem_assumps, stem_sid) in stem_variants {
                record(
                    stem.clone(),
                    stem_cost,
                    stem_assumps.clone(),
                    Some(stem_sid),
                    Some(stem_sid),
                    false,
                );
                for (nasal_sid, del_rule_id, place_penalty) in &omitted_nasals {
                    if let Some(nasal_not) = self.base_notations.get(nasal_sid).copied() {
                        let mut prefixed = String::with_capacity(nasal_not.len() + stem.len());
                        prefixed.push_str(nasal_not);
                        prefixed.push_str(&stem);
                        let mut a = stem_assumps.clone();
                        if !a.iter().any(|x| x == del_rule_id) {
                            a.push((*del_rule_id).to_owned());
                        }
                        let prop_cost = if self.proposed_notations.contains(nasal_not) {
                            3
                        } else {
                            0
                        };
                        record(
                            prefixed,
                            stem_cost + 1 + place_penalty + post_cons_nasal_penalty + prop_cost,
                            a,
                            Some(*nasal_sid),
                            Some(stem_sid),
                            true,
                        );
                    }
                }
            }
        }

        results.into_values().collect()
    }

    fn is_vowel_letter(&self, letter: &LetterDef) -> bool {
        if !letter.sounds.is_empty() {
            return letter.sounds.iter().all(|sid| {
                self.sounds_by_id
                    .get(sid.as_str())
                    .is_some_and(|s| s.class == SoundClass::Vowel)
            });
        }
        self.ortho.rule.iter().any(|rule| {
            if let RuleAction::Replace(SegmentReplacement::Letters(rep)) = &rule.action
                && rep.len() == 1
                && rep[0] == letter.id
                && let Some(seq) = self.invert_match_to_sounds(rule)
            {
                !seq.is_empty()
                    && seq.iter().all(|seg| {
                        self.sounds_by_id
                            .get(seg.id.as_str())
                            .is_some_and(|s| s.class == SoundClass::Vowel)
                    })
            } else {
                false
            }
        })
    }

    fn forms_labiovelar_with_neighbour(&self, letters: &[&'a LetterDef], pos: usize) -> bool {
        for rule in &self.ortho.rule {
            if let RuleAction::Replace(SegmentReplacement::Sounds(target)) = &rule.action
                && target.len() == 2
            {
                let first_matches = letters[pos].sounds.iter().any(|s| s == &target[0]);
                if first_matches
                    && letters
                        .get(pos + 1)
                        .is_some_and(|n| n.sounds.iter().any(|s| s == &target[1]))
                {
                    return true;
                }
                let second_matches = letters[pos].sounds.iter().any(|s| s == &target[1]);
                if second_matches
                    && pos > 0
                    && letters[pos - 1].sounds.iter().any(|s| s == &target[0])
                {
                    return true;
                }
            }
        }
        false
    }

    fn is_diphthong_member(&self, letters: &[&'a LetterDef], pos: usize) -> bool {
        for rule in &self.ortho.rule {
            if rule.stage == RuleStage::Cluster
                && matches!(
                    rule.action,
                    RuleAction::Replace(SegmentReplacement::FromLetterTable(_))
                )
                && rule.r#match.len() == 2
            {
                let match_pair = |a: &LetterDef, b: &LetterDef| -> bool {
                    a.sounds.iter().any(|sa| {
                        b.sounds.iter().any(|sb| {
                            self.sounds_by_id.get(sa.as_str()).is_some_and(|da| {
                                self.sounds_by_id.get(sb.as_str()).is_some_and(|db| {
                                    matches_pattern(
                                        &rule.r#match[0],
                                        &segment_from_sound_def(da),
                                        &[],
                                    ) && matches_pattern(
                                        &rule.r#match[1],
                                        &segment_from_sound_def(db),
                                        &[],
                                    )
                                })
                            })
                        })
                    })
                };
                if pos > 0 && match_pair(letters[pos - 1], letters[pos]) {
                    return true;
                }
                if letters
                    .get(pos + 1)
                    .is_some_and(|next| match_pair(letters[pos], next))
                {
                    return true;
                }
            }
        }
        false
    }

    fn default_inv_sound(&self, id: &str, assumptions: Vec<String>) -> Option<InvSound> {
        let def = self.sounds_by_id.get(id).copied()?;
        Some(InvSound {
            id: def.id.clone(),
            length: def.length.unwrap_or(SegmentLength::Short),
            nasal: def.nasal.unwrap_or(YesNo::No),
            assumptions,
        })
    }

    fn direct_sound_ids(&self, letter: &'a LetterDef) -> Vec<&'a str> {
        let mut ids: Vec<&str> = letter.sounds.iter().map(String::as_str).collect();
        for rule in &self.ortho.rule {
            if let RuleAction::Replace(SegmentReplacement::Letters(rep)) = &rule.action
                && rep.len() == 1
                && rep[0] == letter.id
                && let Some(SegmentPattern::Spec(spec)) = rule.r#match.first()
            {
                for s in &spec.sound {
                    if !ids.contains(&s.as_str()) {
                        ids.push(s.as_str());
                    }
                }
            }
        }
        ids
    }

    fn invert_match_to_sounds(&self, rule: &'a RuleDef) -> Option<Vec<InvSound>> {
        let mut out = Vec::with_capacity(rule.r#match.len());
        for (idx, pat) in rule.r#match.iter().enumerate() {
            let SegmentPattern::Spec(spec) = pat else {
                return None;
            };
            let sound_id = spec.sound.first()?;
            let def = self.sounds_by_id.get(sound_id.as_str()).copied()?;
            let length = spec
                .length
                .first()
                .copied()
                .or(def.length)
                .unwrap_or(SegmentLength::Short);
            let nasal = spec
                .nasal
                .first()
                .copied()
                .or(def.nasal)
                .unwrap_or(YesNo::No);
            let assump = if idx == 0 {
                vec![rule.id.clone()]
            } else {
                Vec::new()
            };
            out.push(InvSound {
                id: def.id.clone(),
                length,
                nasal,
                assumptions: assump,
            });
        }
        Some(out)
    }

    fn vowel_length_rule(&self, sound_id: &str) -> Option<&'a str> {
        for rule in &self.ortho.rule {
            if rule.stage == RuleStage::Feature
                && let RuleAction::Set(features) = &rule.action
                && features.length == Some(SegmentLength::Short)
                && let Some(pat) = rule.r#match.first()
                && pattern_matches_sound_id(pat, sound_id, SoundClass::Vowel)
            {
                return Some(rule.id.as_str());
            }
        }
        None
    }

    fn vowel_nasal_rule(&self) -> Option<&'a str> {
        for rule in &self.ortho.rule {
            if rule.stage == RuleStage::Feature
                && let RuleAction::Set(features) = &rule.action
                && features.nasal == Some(YesNo::No)
                && let Some(SegmentPattern::Spec(spec)) = rule.r#match.first()
                && (spec.class.is_empty() || spec.class.contains(&SoundClass::Vowel))
            {
                return Some(rule.id.as_str());
            }
        }
        None
    }

    fn consonant_geminate_rule(&self) -> Option<&'a str> {
        for rule in &self.ortho.rule {
            if rule.stage == RuleStage::Feature
                && let RuleAction::Set(features) = &rule.action
                && features.length == Some(SegmentLength::Short)
                && let Some(SegmentPattern::Spec(spec)) = rule.r#match.first()
                && spec.class.contains(&SoundClass::Consonant)
            {
                return Some(rule.id.as_str());
            }
        }
        None
    }

    fn phonology_gemination_rule(&self) -> Option<&'a str> {
        for rule in &self.phon.rule {
            if rule.stage == RuleStage::Phonology
                && matches!(rule.action, RuleAction::Merge(_))
                && rule.r#match.len() == 2
            {
                return Some(rule.id.as_str());
            }
        }
        None
    }

    fn proposed_only_without_phon_context(&self, sound_id: &str, right_sound_ids: &[&str]) -> bool {
        let Some(base_not) = self.base_notations.get(sound_id).copied() else {
            return false;
        };
        if !self.proposed_notations.contains(base_not) {
            return false;
        }
        // If this sound only exists as a `proposed` direct notation and can arise from a
        // contextual phonology rule, only emit it from another letter when that context matches.
        let has_context_rule = self.phon.rule.iter().any(|rule| {
            rule.stage == RuleStage::Phonology
                && matches!(
                    &rule.action,
                    RuleAction::Replace(SegmentReplacement::Sounds(t))
                        if t.len() == 1 && t[0] == sound_id
                )
        });
        has_context_rule
            && self
                .phon_replace_sources(sound_id, right_sound_ids)
                .is_empty()
    }

    fn phon_replace_sources(
        &self,
        produced_sound_id: &str,
        right_sound_ids: &[&str],
    ) -> Vec<(&'a str, &'a str)> {
        let mut out = Vec::new();
        for rule in &self.phon.rule {
            if rule.stage == RuleStage::Phonology
                && let RuleAction::Replace(SegmentReplacement::Sounds(target)) = &rule.action
                && target.len() == 1
                && target[0] == produced_sound_id
                && rule.r#match.len() == 1
                && let Some(SegmentPattern::Spec(spec)) = rule.r#match.first()
            {
                let right_ok = match rule.right.first() {
                    None => true,
                    Some(right_pat) => right_sound_ids.iter().any(|rid| {
                        self.sounds_by_id.get(rid).is_some_and(|rdef| {
                            let seg = segment_from_sound_def(rdef);
                            matches_pattern(right_pat, &seg, &[])
                        })
                    }),
                };
                if right_ok {
                    for src_id in &spec.sound {
                        out.push((src_id.as_str(), rule.id.as_str()));
                    }
                }
            }
        }
        out
    }

    fn omitted_nasals_before(
        &self,
        right_sdef: &SoundDef,
        disabled_rules: &BTreeSet<&str>,
    ) -> Vec<(&'a str, &'a str, usize)> {
        // `eld.nasal-stop` drops `m` and `n` before any non-velar stop; homorganic pairs
        // (`m`+`p`/`b`, `n`+`t`/`d`) have penalty 0 while heterorganic pairs (`m`+`t`/`d`,
        // `n`+`p`/`b`) have penalty 1 so homorganic restorations rank ahead. Velar stops
        // assimilate `n -> ŋ` via `gem.velar-nasal` instead.
        if right_sdef.manner != Some(Manner::Stop)
            || matches!(right_sdef.place, Some(Place::Velar | Place::Labiovelar))
        {
            return Vec::new();
        }
        let right_seg = segment_from_sound_def(right_sdef);
        let mut out = Vec::new();
        for rule in &self.ortho.rule {
            if disabled_rules.contains(rule.id.as_str()) {
                continue;
            }
            if matches!(rule.action, RuleAction::Delete)
                && rule.r#match.len() == 1
                && let Some(right_pat) = rule.right.first()
                && matches_pattern(right_pat, &right_seg, &[])
            {
                for s in self.all_sounds {
                    if matches!(s.place, Some(Place::Velar | Place::Labiovelar)) {
                        continue;
                    }
                    let s_seg = segment_from_sound_def(s);
                    if matches_pattern(&rule.r#match[0], &s_seg, &[]) {
                        let place_penalty = if nasal_place_agrees(s.place, right_sdef.place) {
                            0
                        } else {
                            1
                        };
                        out.push((s.id.as_str(), rule.id.as_str(), place_penalty));
                    }
                }
            }
        }
        out
    }
}

fn nasal_place_agrees(nasal_place: Option<Place>, stop_place: Option<Place>) -> bool {
    matches!(
        (nasal_place, stop_place),
        (Some(Place::Labial), Some(Place::Labial))
            | (
                Some(Place::Dental | Place::Alveolar),
                Some(Place::Dental | Place::Alveolar)
            )
    )
}

fn normalize_candidate_text(text: &str) -> String {
    text.nfc()
        .collect::<String>()
        .trim_start_matches('*')
        .to_owned()
}

fn fold_lookup_key(alphabet: &Alphabet, phon_id: &str, text: &str) -> String {
    if let Ok(seg) = alphabet.normalise_and_segment(phon_id, text) {
        return seg.normalised_text;
    }
    text.nfc()
        .collect::<String>()
        .trim_start_matches('*')
        .to_lowercase()
}

fn pattern_matches_sound_id(pat: &SegmentPattern, sound_id: &str, class: SoundClass) -> bool {
    match pat {
        SegmentPattern::Boundary(_) => false,
        SegmentPattern::Spec(spec) => {
            (spec.class.is_empty() || spec.class.contains(&class))
                && (spec.sound.is_empty() || spec.sound.iter().any(|s| s == sound_id))
        }
    }
}

fn rank_word_candidates(
    inverter: &Inverter<'_>,
    letters: &[&LetterDef],
    rune_key: &RuneKey,
    canonical_runes: &str,
    expanded: &[ExpandedCandidate],
    lexicon: Option<&dyn Lexicon>,
    max_candidates: usize,
) -> (Vec<Candidate>, bool) {
    let alphabet = inverter.alphabet;
    let phon_id = inverter.phon.id.as_str();
    let language = inverter.phon.language.as_str();

    let mut expanded_info: BTreeMap<String, (usize, &Vec<String>)> = BTreeMap::new();
    for item in expanded {
        let key = fold_lookup_key(alphabet, phon_id, &item.text);
        expanded_info
            .entry(key)
            .or_insert((item.prior_cost, &item.assumptions));
    }

    struct RankedEntry {
        weight: u32,
        prior: usize,
        candidate: Candidate,
    }

    let mut ranked: Vec<RankedEntry> = Vec::new();
    let mut covered_folded: BTreeSet<String> = BTreeSet::new();

    if let Some(lex) = lexicon {
        let rk_hits = lex.by_rune_key(rune_key);
        let mut seen_rk_entries: BTreeSet<(String, Option<String>)> = BTreeSet::new();
        for hit in rk_hits {
            let norm_text = normalize_candidate_text(&hit.candidate);
            let folded = fold_lookup_key(alphabet, phon_id, &hit.candidate);
            let (prior, assumps) = expanded_info
                .get(&folded)
                .map(|(p, a)| (*p, (*a).clone()))
                .unwrap_or_else(|| (0, Vec::new()));
            if seen_rk_entries.insert((norm_text.clone(), Some(hit.entry_id.clone()))) {
                covered_folded.insert(folded);
                let source = CandidateSource::RuneKey(hit.kind);
                let score = compute_display_score(source, hit.weight, prior);
                ranked.push(RankedEntry {
                    weight: hit.weight,
                    prior,
                    candidate: Candidate {
                        text: norm_text,
                        entry_id: Some(hit.entry_id),
                        detail: hit.detail,
                        source,
                        score,
                        assumptions: assumps,
                    },
                });
            }
        }

        let query_refs: Vec<&str> = expanded
            .iter()
            .map(|item| item.text.as_str())
            .filter(|t| !covered_folded.contains(&fold_lookup_key(alphabet, phon_id, t)))
            .collect();
        if !query_refs.is_empty() {
            let known_hits = lex.known(language, &query_refs);
            let mut seen_known: BTreeSet<(String, Option<String>)> = BTreeSet::new();
            let mut extra_verified = 0usize;
            for hit in known_hits {
                let norm_text = normalize_candidate_text(&hit.candidate);
                let folded = fold_lookup_key(alphabet, phon_id, &hit.candidate);
                if covered_folded.contains(&folded) {
                    continue;
                }
                let matched = expanded_info
                    .get(&folded)
                    .map(|(p, a)| (*p, (*a).clone()))
                    .or_else(|| {
                        if extra_verified >= MAX_EXTRA_LEXICON_HITS {
                            return None;
                        }
                        extra_verified += 1;
                        inverter.verify_and_score_unexpanded(&norm_text, letters, canonical_runes)
                    });
                if let Some((prior, assumps)) = matched
                    && seen_known.insert((norm_text.clone(), Some(hit.entry_id.clone())))
                {
                    let source = CandidateSource::Known;
                    let score = compute_display_score(source, hit.weight, prior);
                    ranked.push(RankedEntry {
                        weight: hit.weight,
                        prior,
                        candidate: Candidate {
                            text: norm_text,
                            entry_id: Some(hit.entry_id),
                            detail: hit.detail,
                            source,
                            score,
                            assumptions: assumps,
                        },
                    });
                }
            }
            for entry in &ranked {
                if entry.candidate.source == CandidateSource::Known {
                    covered_folded.insert(fold_lookup_key(
                        alphabet,
                        phon_id,
                        &entry.candidate.text,
                    ));
                }
            }
        }
    }

    for item in expanded {
        let folded = fold_lookup_key(alphabet, phon_id, &item.text);
        if covered_folded.contains(&folded) {
            continue;
        }
        let source = CandidateSource::Unknown;
        let score = compute_display_score(source, 0, item.prior_cost);
        ranked.push(RankedEntry {
            weight: 0,
            prior: item.prior_cost,
            candidate: Candidate {
                text: normalize_candidate_text(&item.text),
                entry_id: None,
                detail: None,
                source,
                score,
                assumptions: item.assumptions.clone(),
            },
        });
    }

    ranked.sort_by(|a, b| {
        source_tier(b.candidate.source)
            .cmp(&source_tier(a.candidate.source))
            .then_with(|| b.weight.cmp(&a.weight))
            .then_with(|| a.prior.cmp(&b.prior))
            .then_with(|| a.candidate.text.cmp(&b.candidate.text))
            .then_with(|| a.candidate.entry_id.cmp(&b.candidate.entry_id))
    });

    let truncated = ranked.len() > max_candidates;
    let out: Vec<Candidate> = ranked
        .into_iter()
        .take(max_candidates)
        .map(|entry| entry.candidate)
        .collect();
    (out, truncated)
}

const fn source_tier(source: CandidateSource) -> u8 {
    match source {
        CandidateSource::RuneKey(HitKind::InscriptionReading) => 4,
        CandidateSource::RuneKey(HitKind::Lemma) => 3,
        CandidateSource::RuneKey(HitKind::Form) => 2,
        CandidateSource::Known => 1,
        CandidateSource::Unknown => 0,
    }
}

fn compute_display_score(source: CandidateSource, weight: u32, prior_cost: usize) -> u32 {
    let base: u32 = match source {
        CandidateSource::RuneKey(HitKind::InscriptionReading) => SCORE_BASE_INSCRIPTION,
        CandidateSource::RuneKey(HitKind::Lemma) => SCORE_BASE_LEMMA,
        CandidateSource::RuneKey(HitKind::Form) => SCORE_BASE_FORM,
        CandidateSource::Known => SCORE_BASE_KNOWN,
        CandidateSource::Unknown => SCORE_BASE_UNKNOWN,
    };
    let bounded_weight = weight.min(MAX_DISPLAY_WEIGHT);
    let penalty = u32::try_from(prior_cost).unwrap_or(u32::MAX).min(99_999);
    base.saturating_add(bounded_weight).saturating_sub(penalty)
}
