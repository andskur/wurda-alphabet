//! Runic reader turning Unicode runes into transliteration, rune keys, and ranked candidates.

use std::collections::{BTreeMap, BTreeSet};

use unicode_normalization::UnicodeNormalization;

use crate::Alphabet;
use crate::error::{AlphabetError, Span};
use crate::model::{
    Boundary, FeatureSet, FlatSegmentPattern, FlatSegmentPatternSpec, LetterDef, Manner,
    OrthographyProfile, PhonologyProfile, Place, RuleAction, RuleDef, RuleMode, RuleStage,
    ScriptFile, SegmentLength, SegmentPattern, SegmentPatternSpec, SegmentReplacement, Separator,
    SoundClass, SoundDef, VowelBackness, VowelHeight, YesNo,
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

/// Total safety bound on DFS search nodes per word across budgets and modes.
const MAX_TOTAL_SEARCH_NODES_PER_WORD: usize = 50_000;

/// Maximum number of forward write-back checks permitted per word during expansion.
const MAX_WRITE_BACK_CHECKS_PER_WORD: usize = 250;

/// Maximum number of unverified probe strings passed to `Lexicon::known` after the
/// write-back-verified expansion cap is reached.
const MAX_KNOWN_ONLY_PROBES: usize = 900;

/// Maximum DFS nodes spent collecting `Lexicon::known` probe strings per word.
const MAX_PROBE_NODES_PER_WORD: usize = 2_500;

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
    /// Whether candidate expansion, verification, unexpanded hit capping, or `max_candidates`
    /// skipped at least one unexplored candidate or search subtree. Can be `true` even when
    /// `candidates` is empty if the per-word node or write-back budget was reached.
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
        let warnings = collect_read_warnings(&parsed_words, Some(script), None);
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
    let warnings = collect_read_warnings(&parsed_words, Some(script), Some(ortho));
    let major = ortho.version.split('.').next().unwrap_or("1");
    let inverter = Inverter::new(alphabet, script, alphabet.sounds(), phon, ortho)?;

    let expansion_cap = usize::from(req.max_candidates).saturating_mul(2).max(80);
    let write_cap = MAX_WRITE_BACK_CHECKS_PER_WORD;
    let probe_cap = if lexicon.is_some() {
        MAX_KNOWN_ONLY_PROBES
    } else {
        0
    };

    let mut words = Vec::with_capacity(parsed_words.len());
    for parsed in parsed_words {
        let rune_key = RuneKey::from_parts(ortho.key_namespace(), major, &parsed.transliteration);
        let letter_refs: Vec<&LetterDef> = parsed.letters.iter().map(|(def, _)| *def).collect();

        let (expanded, probes, expansion_truncated) = inverter.expand_word(
            &letter_refs,
            &parsed.canonical_runes,
            expansion_cap,
            write_cap,
            probe_cap,
        );
        let (candidates, cap_truncated) = rank_word_candidates(
            &inverter,
            &letter_refs,
            &rune_key,
            &parsed.canonical_runes,
            &expanded,
            &probes,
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
        if script.font_note.is_none() && runes.chars().all(|ch| tr.char_target(ch).is_some()) {
            return Ok(script);
        }
    }
    // A script that needs its own font is only taken when a letter belongs to no other script.
    // Staveless runes borrow the code points of other runes, so they never name their script.
    for (script, tr) in &translits {
        let own_letter = |ch: char| {
            !translits
                .iter()
                .any(|(other, tr)| other.id != script.id && tr.char_target(ch).is_some())
        };
        if runes.chars().all(|ch| tr.char_target(ch).is_some()) && runes.chars().any(own_letter) {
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
        crate::model::map_of(script.letter.iter().map(|l| (l.id.as_str(), l)));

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
    script: Option<&ScriptFile>,
    ortho: Option<&OrthographyProfile>,
) -> Vec<Warning> {
    let mut warnings = Vec::new();
    let mut warned_unattested = BTreeSet::new();
    let mut warned_disputed = BTreeSet::new();

    if let Some(s) = script
        && let Some(font_note) = &s.font_note
    {
        warnings.push(Warning {
            kind: WarningKind::FontRequired,
            message: font_note.clone(),
            subject: Some(s.id.clone()),
            span: None,
        });
    }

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
    last_consonant_doubled: bool,
    starts_with_omitted_nasal: Option<&'a str>,
    starts_with_velar_stop: bool,
}

#[derive(Debug, Clone)]
struct SlotOption<'a> {
    notation: String,
    cost: usize,
    assumptions: Vec<String>,
    first_cons: Option<&'a str>,
    last_cons: Option<&'a str>,
    last_cons_doubled: bool,
    omitted_nasal: Option<&'a str>,
}

#[derive(Debug, Clone)]
struct ChoiceMeta<'a> {
    cost: usize,
    assumptions: Vec<String>,
    first_cons: Option<&'a str>,
    last_cons: Option<&'a str>,
    last_cons_doubled: bool,
    starts_with_omitted_nasal: Option<&'a str>,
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
    fast: FastEngine<'a>,
    letter_chars: BTreeMap<&'a str, &'a str>,
    empty_toggles: BTreeSet<&'a str>,
    notations: Vec<((&'a str, SegmentLength, YesNo), &'a str)>,
    base_notations: Vec<(&'a str, &'a str)>,
    proposed_notations: BTreeSet<&'a str>,
    nasal_sound_ids: BTreeSet<&'a str>,
    phon_has_always_gemination: bool,
    ortho_has_always_geminate: bool,
    velar_assimilation: Option<(&'a str, &'a str, &'a str)>,
    element_boundary_notation: Option<&'a str>,
}

impl<'a> Inverter<'a> {
    fn new(
        alphabet: &'a Alphabet,
        script: &'a ScriptFile,
        all_sounds: &'a [SoundDef],
        phon: &'a PhonologyProfile,
        ortho: &'a OrthographyProfile,
    ) -> Result<Self, AlphabetError> {
        let sounds_by_id: BTreeMap<&str, &SoundDef> =
            crate::model::map_of(all_sounds.iter().map(|s| (s.id.as_str(), s)));
        let lookup = RuleLookup::with_script(all_sounds, script);
        let fast = FastEngine::new(all_sounds, phon, ortho, script)?;
        let letter_chars: BTreeMap<&str, &str> = crate::model::map_of(
            script
                .letter
                .iter()
                .filter_map(|l| l.char.as_deref().map(|ch| (l.id.as_str(), ch))),
        );
        let mut notations: Vec<((&str, SegmentLength, YesNo), &str)> = Vec::new();
        let mut base_notations: Vec<(&str, &str)> = Vec::new();
        let mut proposed_notations: BTreeSet<&str> = BTreeSet::new();
        let mut element_boundary_notation: Option<&'a str> = None;

        for seg in &phon.segment {
            if seg.sound == "+" && element_boundary_notation.is_none() {
                element_boundary_notation = Some(seg.notation.as_str());
            }
            if seg.proposed {
                proposed_notations.insert(seg.notation.as_str());
                continue;
            }
            if let Some(sdef) = sounds_by_id.get(seg.sound.as_str()).copied() {
                let default_len = sdef.length.unwrap_or(SegmentLength::Short);
                let default_nasal = sdef.nasal.unwrap_or(YesNo::No);
                let len = seg
                    .features
                    .as_ref()
                    .and_then(|f| f.length)
                    .unwrap_or(default_len);
                let nasal = seg
                    .features
                    .as_ref()
                    .and_then(|f| f.nasal)
                    .unwrap_or(default_nasal);
                let key = (sdef.id.as_str(), len, nasal);
                let n = seg.notation.as_str();
                if !notations.contains(&(key, n)) {
                    notations.push((key, n));
                }
                if len == default_len && nasal == default_nasal {
                    let bkey = (sdef.id.as_str(), n);
                    if !base_notations.contains(&bkey) {
                        base_notations.push(bkey);
                    }
                }
            }
        }
        // Fallbacks for sounds/feature combinations that only have `proposed` notations (e.g. `ê`, `ŋ`).
        for seg in &phon.segment {
            if let Some(sdef) = sounds_by_id.get(seg.sound.as_str()).copied() {
                let default_len = sdef.length.unwrap_or(SegmentLength::Short);
                let default_nasal = sdef.nasal.unwrap_or(YesNo::No);
                let len = seg
                    .features
                    .as_ref()
                    .and_then(|f| f.length)
                    .unwrap_or(default_len);
                let nasal = seg
                    .features
                    .as_ref()
                    .and_then(|f| f.nasal)
                    .unwrap_or(default_nasal);
                let key = (sdef.id.as_str(), len, nasal);
                let n = seg.notation.as_str();
                if !notations.iter().any(|(k, _)| *k == key) {
                    notations.push((key, n));
                }
                let sid = sdef.id.as_str();
                if !base_notations.iter().any(|(s, _)| *s == sid) {
                    base_notations.push((sid, n));
                }
            }
        }

        let nasal_sound_ids: BTreeSet<&'a str> = all_sounds
            .iter()
            .filter(|s| s.manner == Some(Manner::Nasal))
            .map(|s| s.id.as_str())
            .collect();

        let phon_has_always_gemination = phon.rule.iter().any(|r| {
            r.mode == RuleMode::Always
                && matches!(r.action, RuleAction::Merge(_))
                && r.r#match.len() == 2
                && r.left.is_empty()
                && r.right.is_empty()
                && matches!(
                    &r.r#match[1],
                    SegmentPattern::Spec(sp) if sp.same_as == Some(0)
                )
        });
        let ortho_has_always_geminate = ortho.rule.iter().any(|r| {
            r.mode == RuleMode::Always
                && matches!(
                    r.r#match.first(),
                    Some(SegmentPattern::Spec(sp))
                        if sp.class.contains(&SoundClass::Consonant)
                            && sp.length.contains(&SegmentLength::Long)
                )
                && match &r.action {
                    RuleAction::Set(f) => f.length == Some(SegmentLength::Short),
                    RuleAction::Replace(SegmentReplacement::FromLetterTable(_)) => true,
                    _ => false,
                }
        });

        let mut velar_assimilation = None;
        for phon_r in &phon.rule {
            if matches!(phon_r.mode, RuleMode::Always | RuleMode::Default)
                && phon_r.r#match.len() == 1
                && let RuleAction::Replace(SegmentReplacement::Sounds(target)) = &phon_r.action
                && target.len() == 1
                && let Some(SegmentPattern::Spec(m_spec)) = phon_r.r#match.first()
                && m_spec.sound.len() == 1
                && let Some(SegmentPattern::Spec(r_spec)) = phon_r.right.first()
                && (r_spec
                    .place
                    .iter()
                    .any(|p| matches!(p, Place::Velar | Place::Labiovelar))
                    || r_spec.sound.iter().any(|sid| {
                        sounds_by_id.get(sid.as_str()).is_some_and(|s| {
                            matches!(s.place, Some(Place::Velar | Place::Labiovelar))
                        })
                    }))
            {
                let src_sid = m_spec.sound[0].as_str();
                let tgt_sid = target[0].as_str();
                if let Some(ortho_r) = ortho.rule.iter().find(|or| {
                    or.mode == RuleMode::Default
                        && or.r#match.iter().any(|mp| {
                            matches!(
                                mp,
                                SegmentPattern::Spec(sp) if sp.sound.iter().any(|s| s == tgt_sid)
                            )
                        })
                }) {
                    velar_assimilation = Some((src_sid, tgt_sid, ortho_r.id.as_str()));
                    break;
                }
            }
        }

        Ok(Self {
            alphabet,
            sounds_by_id,
            all_sounds,
            ortho,
            phon,
            lookup,
            fast,
            letter_chars,
            empty_toggles: BTreeSet::new(),
            notations,
            base_notations,
            proposed_notations,
            nasal_sound_ids,
            phon_has_always_gemination,
            ortho_has_always_geminate,
            velar_assimilation,
            element_boundary_notation,
        })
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

    fn toggled_group_count(&self, toggled_ids: &BTreeSet<&str>) -> usize {
        self.ortho
            .rule
            .iter()
            .filter(|rule| match rule.mode {
                RuleMode::Default => toggled_ids.contains(rule.id.as_str()),
                RuleMode::Variant => {
                    rule.replaces.is_none() && toggled_ids.contains(rule.id.as_str())
                }
                RuleMode::Always => false,
            })
            .count()
    }

    fn toggled_mask_for_ids(&self, toggled_ids: &BTreeSet<&str>) -> Vec<bool> {
        self.ortho
            .rule
            .iter()
            .map(|r| toggled_ids.contains(r.id.as_str()))
            .collect()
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
            if self.toggled_group_count(&t) <= 2 && !toggle_candidates.contains(&t) {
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
                    if step.rule.ends_with(".letters")
                        || step.rule == "eld.diphthong"
                        || step.rule.ends_with(".separator")
                        || step.rule.starts_with("eld.labiovelar.")
                    {
                        continue;
                    }
                    if !assumps.contains(&step.rule) {
                        assumps.push(step.rule.clone());
                    }
                    if step.rule.ends_with(".geminate") || step.rule.ends_with(".gemination") {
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
        probe_cap: usize,
    ) -> (Vec<ExpandedCandidate>, Vec<String>, bool) {
        let disabled_sets = self.consistent_disabled_rule_sets(letters);
        let valid_modes: Vec<(&BTreeSet<&'a str>, BTreeSet<&'a str>)> = disabled_sets
            .iter()
            .filter_map(|disabled| {
                let toggled = self.toggled_ids_from_disabled(disabled);
                (self.toggled_group_count(&toggled) <= 2).then_some((disabled, toggled))
            })
            .collect();
        let mut best_by_text: BTreeMap<String, ExpandedCandidate> = BTreeMap::new();
        let mut all_probes: BTreeSet<String> = BTreeSet::new();
        let mut truncated = false;
        let mode_count = valid_modes.len().max(1);
        let mut nodes_remaining = MAX_TOTAL_SEARCH_NODES_PER_WORD;
        let mut writes_remaining = write_cap;
        let mut probe_nodes_remaining = MAX_PROBE_NODES_PER_WORD;
        let mut buf_a = Vec::with_capacity(64);
        let mut buf_b = Vec::with_capacity(64);

        let mode_weight = |toggled: &BTreeSet<&str>| -> usize {
            match self.toggled_group_count(toggled) {
                0 => 4,
                1 => 2,
                _ => 1,
            }
        };
        let mut remaining_weight: usize = valid_modes.iter().map(|(_, t)| mode_weight(t)).sum();
        remaining_weight = remaining_weight.max(1);

        for (idx, (disabled, toggled_ids)) in valid_modes.iter().enumerate() {
            let is_primary_default = idx == 0 && toggled_ids.is_empty() && mode_count > 2;
            let w = mode_weight(toggled_ids);
            let denom = remaining_weight.max(1);
            let (node_budget, write_budget, probe_node_budget, mode_probe_cap) =
                if is_primary_default {
                    (
                        nodes_remaining / 2,
                        writes_remaining / 2,
                        probe_nodes_remaining / 2,
                        probe_cap / 2,
                    )
                } else {
                    (
                        nodes_remaining.saturating_mul(w) / denom,
                        writes_remaining.saturating_mul(w) / denom,
                        probe_nodes_remaining.saturating_mul(w) / denom,
                        if probe_cap == 0 {
                            0
                        } else {
                            probe_cap.saturating_sub(all_probes.len()).saturating_mul(w) / denom
                        },
                    )
                };
            remaining_weight = remaining_weight.saturating_sub(w);
            let toggled_mask = self.toggled_mask_for_ids(toggled_ids);
            let (mode_cands, mode_probes, mode_trunc, nodes_used, writes_used, probe_nodes_used) =
                self.expand_word_for_mode(
                    letters,
                    canonical_runes,
                    disabled,
                    toggled_ids,
                    &toggled_mask,
                    expansion_cap,
                    node_budget,
                    write_budget,
                    mode_probe_cap,
                    probe_node_budget,
                    &best_by_text,
                    &all_probes,
                    &mut buf_a,
                    &mut buf_b,
                );
            nodes_remaining = nodes_remaining.saturating_sub(nodes_used);
            writes_remaining = writes_remaining.saturating_sub(writes_used);
            probe_nodes_remaining = probe_nodes_remaining.saturating_sub(probe_nodes_used);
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
            for p in mode_probes {
                if !best_by_text.contains_key(&p) && all_probes.len() < probe_cap {
                    all_probes.insert(p);
                }
            }
        }

        let mut ordered: Vec<ExpandedCandidate> = best_by_text.into_values().collect();
        ordered.sort_by(|a, b| {
            a.prior_cost
                .cmp(&b.prior_cost)
                .then_with(|| a.text.cmp(&b.text))
        });
        let mut probes_out: Vec<String> = Vec::new();
        let mut seen_probes: BTreeSet<String> = BTreeSet::new();
        if ordered.len() > expansion_cap {
            for dropped in ordered.drain(expansion_cap..) {
                if probes_out.len() < probe_cap && seen_probes.insert(dropped.text.clone()) {
                    probes_out.push(dropped.text);
                }
            }
            truncated = true;
        }
        let kept_texts: BTreeSet<&str> = ordered.iter().map(|c| c.text.as_str()).collect();
        for p in all_probes {
            if probes_out.len() >= probe_cap {
                break;
            }
            if !kept_texts.contains(p.as_str()) && seen_probes.insert(p.clone()) {
                probes_out.push(p);
            }
        }
        (ordered, probes_out, truncated)
    }

    #[allow(clippy::too_many_arguments)]
    fn expand_word_for_mode(
        &self,
        letters: &[&'a LetterDef],
        canonical_runes: &str,
        disabled_rules: &BTreeSet<&str>,
        toggled_ids: &BTreeSet<&str>,
        toggled_mask: &[bool],
        expansion_cap: usize,
        node_budget: usize,
        write_budget: usize,
        probe_cap: usize,
        probe_node_budget: usize,
        prev_best: &BTreeMap<String, ExpandedCandidate>,
        prev_probes: &BTreeSet<String>,
        buf_a: &mut Vec<FastSeg>,
        buf_b: &mut Vec<FastSeg>,
    ) -> (
        Vec<ExpandedCandidate>,
        Vec<String>,
        bool,
        usize,
        usize,
        usize,
    ) {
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
            return (Vec::new(), Vec::new(), false, 0, 0, 0);
        }

        let max_budget = min_total.saturating_add(16);
        let mut leaf_cache: BTreeMap<String, bool> = BTreeMap::new();
        let mut ordered: Vec<ExpandedCandidate> = Vec::new();
        let mut probes: Vec<String> = Vec::new();
        let mut truncated = false;
        let mut nodes_left = node_budget;
        let mut write_checks_left = write_budget;
        let mut probe_nodes_left = probe_node_budget;
        let velar_prune_rule = self
            .velar_assimilation
            .filter(|&(_, _, ortho_def_id)| !toggled_ids.contains(ortho_def_id));

        let mut cur_text = String::new();
        let mut cur_assumptions: Vec<String> = Vec::new();

        for budget in min_total..=max_budget {
            self.dfs_expand(
                0,
                budget,
                max_budget,
                budget,
                None,
                false,
                letters,
                canonical_runes,
                toggled_mask,
                velar_prune_rule,
                expansion_cap,
                probe_cap,
                &choices_by_pos,
                &min_cost_suffix,
                &mut cur_text,
                &mut cur_assumptions,
                &mut leaf_cache,
                &mut ordered,
                &mut probes,
                prev_best,
                prev_probes,
                &mut nodes_left,
                &mut write_checks_left,
                &mut probe_nodes_left,
                &mut truncated,
                buf_a,
                buf_b,
            );
            let verify_done = ordered.len() >= expansion_cap || write_checks_left == 0;
            if nodes_left == 0
                || (verify_done && (probes.len() >= probe_cap || probe_nodes_left == 0))
            {
                break;
            }
        }

        let nodes_used = node_budget.saturating_sub(nodes_left);
        let writes_used = write_budget.saturating_sub(write_checks_left);
        let probe_nodes_used = probe_node_budget.saturating_sub(probe_nodes_left);
        (
            ordered,
            probes,
            truncated,
            nodes_used,
            writes_used,
            probe_nodes_used,
        )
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
            // Even when a nasal rune precedes a stop rune, default mode remains valid when the
            // pair came from `nasal + omitted nasal + stop` (such as `anmba` -> `ᚨᚾᛒᚨ`) or a `+`
            // element boundary (such as `ē₂nmgm+k` -> `ᛇᚾᚷᛗᚲ`), so keep both modes available.
            if matches!(def_rule.action, RuleAction::Delete)
                && let (Some(pat_m), Some(pat_r)) =
                    (def_rule.r#match.first(), def_rule.right.first())
            {
                let has_explicit_written = letters.windows(2).any(|pair| {
                    self.letter_matches_written_nasal_stop_pair(pair[0], pair[1], pat_m, pat_r)
                });
                if has_explicit_written && !variants.is_empty() {
                    ambiguous_pairs.push((def_id, variants[0]));
                    for extra in &variants[1..] {
                        disabled.insert(extra.id.as_str());
                    }
                } else {
                    for v in variants {
                        disabled.insert(v.id.as_str());
                    }
                }
                continue;
            }

            // 1b. Written/Delete pairs (such as `yf.nasal-nonvelar-stop` vs
            // `yf.nasal-nonvelar-stop-omitted`), where the default writes the nasal and the
            // variant omits it before a matching right context.
            if variants.len() == 1
                && matches!(variants[0].action, RuleAction::Delete)
                && let Some(pat_r) = variants[0].right.first()
            {
                let v = variants[0];
                let has_stop_after_first = letters.iter().skip(1).any(|l| {
                    self.direct_sound_ids(l).iter().any(|sid| {
                        self.sounds_by_id.get(sid).is_some_and(|sdef| {
                            matches_pattern(pat_r, &segment_from_sound_def(sdef), &[])
                        })
                    })
                });
                if has_stop_after_first {
                    ambiguous_pairs.push((def_id, v));
                } else {
                    disabled.insert(v.id.as_str());
                }
                continue;
            }

            // 2. Letter-replacement pairs (such as `eld.e2-eihwaz` on `ᛇ`, `eld.ng-split` on `ᚾᚷ`,
            // or multi-variant groups such as `yf.o-ogonek-a` -> `o`/`u` and `yf.ok-auk` -> `uk`/`ok`).
            if !variants.is_empty()
                && variants.iter().all(|v| {
                    matches!(
                        &v.action,
                        RuleAction::Replace(SegmentReplacement::Letters(_))
                    )
                })
            {
                let mut group_unique = false;
                for v in &variants {
                    let RuleAction::Replace(SegmentReplacement::Letters(v_lets)) = &v.action else {
                        unreachable!()
                    };
                    if v_lets
                        .iter()
                        .any(|lid| letters.iter().any(|l| l.id == *lid && l.sounds.is_empty()))
                    {
                        group_unique = true;
                        break;
                    }
                }
                if group_unique && variants.len() == 1 {
                    disabled.insert(def_id);
                    continue;
                }

                for v in variants {
                    let RuleAction::Replace(SegmentReplacement::Letters(v_lets)) = &v.action else {
                        unreachable!()
                    };
                    let left_is_word_edge = v.left.len() == 1
                        && matches!(v.left[0], SegmentPattern::Boundary(Boundary::Word));
                    let right_is_word_edge = v.right.len() == 1
                        && matches!(v.right[0], SegmentPattern::Boundary(Boundary::Word));
                    let has_non_boundary_right = !v.right.is_empty() && !right_is_word_edge;

                    let requires_velar_right = has_non_boundary_right
                        || (v.r#match.len() == 1
                            && matches!(&v.r#match[0], SegmentPattern::Spec(spec) if spec.sound.len() == 1)
                            && {
                                let SegmentPattern::Spec(spec) = &v.r#match[0] else {
                                    unreachable!()
                                };
                                let target_sid = spec.sound[0].as_str();
                                self.phon.rule.iter().any(|pr| {
                                    pr.stage == RuleStage::Phonology
                                        && !pr.right.is_empty()
                                        && matches!(
                                            &pr.action,
                                            RuleAction::Replace(SegmentReplacement::Sounds(out))
                                                if out.len() == 1 && out[0] == target_sid
                                        )
                                })
                            });
                    let matches_word = if requires_velar_right {
                        let matches_velar_seq = letters.windows(2).any(|pair| {
                            v_lets.len() == 1
                                && pair[0].id == v_lets[0]
                                && self.has_velar_sound(pair[1])
                        });
                        let has_default_letter =
                            if let RuleAction::Replace(SegmentReplacement::Letters(d_lets)) =
                                &def_rule.action
                            {
                                letters.iter().any(|l| d_lets.contains(&l.id))
                            } else {
                                false
                            };
                        matches_velar_seq && !has_default_letter
                    } else if left_is_word_edge && right_is_word_edge {
                        letters.len() == v_lets.len()
                            && letters
                                .iter()
                                .zip(v_lets.iter())
                                .all(|(l, target)| l.id == *target)
                    } else if right_is_word_edge {
                        let min_start = v.left.len();
                        !v_lets.is_empty()
                            && letters.len() >= min_start + v_lets.len()
                            && letters[letters.len() - v_lets.len()..]
                                .iter()
                                .zip(v_lets.iter())
                                .all(|(l, target)| l.id == *target)
                    } else {
                        let min_start = v.left.len();
                        !v_lets.is_empty()
                            && letters.len() >= min_start + v_lets.len()
                            && letters[min_start..].windows(v_lets.len()).any(|win| {
                                win.iter()
                                    .zip(v_lets.iter())
                                    .all(|(l, target)| l.id == *target)
                            })
                    };
                    if matches_word {
                        ambiguous_pairs.push((def_id, v));
                    } else {
                        disabled.insert(v.id.as_str());
                    }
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

        // Generate subsets of size 0, 1, and 2 (matching `expand_word`'s <= 2 toggled groups cap).
        let mut out = Vec::new();
        let n = ambiguous_pairs.len();
        push_mode_set(&mut out, &disabled, &ambiguous_pairs, &[]);
        for i in 0..n {
            push_mode_set(&mut out, &disabled, &ambiguous_pairs, &[i]);
        }
        for i in 0..n {
            for j in (i + 1)..n {
                if ambiguous_pairs[i].0 == ambiguous_pairs[j].0 {
                    continue;
                }
                push_mode_set(&mut out, &disabled, &ambiguous_pairs, &[i, j]);
            }
        }
        out
    }

    fn letter_matches_written_nasal_stop_pair(
        &self,
        left: &LetterDef,
        right: &LetterDef,
        pat_m: &SegmentPattern,
        pat_r: &SegmentPattern,
    ) -> bool {
        let velar_src = self.velar_assimilation.map(|(src, _, _)| src);
        let right_has_non_velar_match = right.sounds.iter().any(|sid| {
            self.sounds_by_id.get(sid.as_str()).is_some_and(|sdef| {
                let seg = segment_from_sound_def(sdef);
                matches_pattern(pat_r, &seg, &[])
                    && !matches!(sdef.place, Some(Place::Velar | Place::Labiovelar))
            })
        });
        let right_has_velar_match = right.sounds.iter().any(|sid| {
            self.sounds_by_id.get(sid.as_str()).is_some_and(|sdef| {
                let seg = segment_from_sound_def(sdef);
                matches_pattern(pat_r, &seg, &[])
                    && matches!(sdef.place, Some(Place::Velar | Place::Labiovelar))
            })
        });
        left.sounds.iter().any(|sid| {
            self.sounds_by_id.get(sid.as_str()).is_some_and(|sdef| {
                let seg = segment_from_sound_def(sdef);
                if !matches_pattern(pat_m, &seg, &[]) {
                    return false;
                }
                right_has_non_velar_match
                    || (right_has_velar_match && velar_src != Some(sdef.id.as_str()))
            })
        })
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
        max_budget: usize,
        rem_budget: usize,
        prev_last_cons: Option<&str>,
        prev_last_doubled: bool,
        letters: &[&'a LetterDef],
        canonical_runes: &str,
        toggled_mask: &[bool],
        velar_prune_rule: Option<(&str, &str, &str)>,
        expansion_cap: usize,
        probe_cap: usize,
        choices_by_pos: &[Vec<PositionChoice<'a>>],
        min_cost_suffix: &[usize],
        cur_text: &mut String,
        cur_assumptions: &mut Vec<String>,
        leaf_cache: &mut BTreeMap<String, bool>,
        ordered: &mut Vec<ExpandedCandidate>,
        probes: &mut Vec<String>,
        prev_best: &BTreeMap<String, ExpandedCandidate>,
        prev_probes: &BTreeSet<String>,
        nodes_left: &mut usize,
        write_checks_left: &mut usize,
        probe_nodes_left: &mut usize,
        truncated: &mut bool,
        buf_a: &mut Vec<FastSeg>,
        buf_b: &mut Vec<FastSeg>,
    ) {
        if rem_budget < min_cost_suffix[pos] {
            return;
        }

        if pos == choices_by_pos.len() {
            if rem_budget == 0 && !leaf_cache.contains_key(cur_text.as_str()) {
                if prev_best
                    .get(cur_text.as_str())
                    .is_some_and(|c| c.prior_cost <= total_budget)
                {
                    leaf_cache.insert(cur_text.clone(), true);
                    return;
                }
                let verify_done = ordered.len() >= expansion_cap || *write_checks_left == 0;
                if !verify_done {
                    *write_checks_left -= 1;
                    let ok = self.fast.writes_back(
                        self.alphabet,
                        cur_text,
                        toggled_mask,
                        canonical_runes,
                        buf_a,
                        buf_b,
                    );
                    let text = cur_text.clone();
                    leaf_cache.insert(text.clone(), ok);
                    if ok {
                        let mut deduped = Vec::with_capacity(cur_assumptions.len());
                        for a in cur_assumptions.iter() {
                            if !deduped.contains(a) {
                                deduped.push(a.clone());
                            }
                        }
                        ordered.push(ExpandedCandidate {
                            text,
                            prior_cost: total_budget,
                            assumptions: deduped,
                        });
                    }
                } else if !prev_probes.contains(cur_text.as_str()) {
                    *truncated = true;
                    if probes.len() < probe_cap {
                        let text = cur_text.clone();
                        leaf_cache.insert(text.clone(), false);
                        probes.push(text);
                    }
                }
            }
            return;
        }

        let verify_done = ordered.len() >= expansion_cap || *write_checks_left == 0;
        if verify_done {
            *truncated = true;
            if probes.len() >= probe_cap || *probe_nodes_left == 0 {
                return;
            }
            *probe_nodes_left -= 1;
        } else {
            if *nodes_left == 0 {
                *truncated = true;
                return;
            }
            *nodes_left -= 1;
        }

        let geminate_collapse_always =
            self.phon_has_always_gemination && self.ortho_has_always_geminate;

        for (ci, choice) in choices_by_pos[pos].iter().enumerate() {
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
            // Profile-derived O(1) prefix pruning for transitions that active rules always collapse.
            if geminate_collapse_always
                && !prev_last_doubled
                && prev_last_cons.is_some()
                && prev_last_cons == choice.first_consonant_sound
            {
                continue;
            }
            if let Some(omitted_sid) = choice.starts_with_omitted_nasal
                && (prev_last_cons == Some(omitted_sid)
                    || velar_prune_rule
                        .is_some_and(|(_, velar_tgt, _)| prev_last_cons == Some(velar_tgt)))
            {
                continue;
            }
            if let Some((src_sid, _, _)) = velar_prune_rule
                && pos > 0
                && prev_last_cons == Some(src_sid)
                && letters[pos - 1].sounds.iter().any(|s| s == src_sid)
                && choice.starts_with_velar_stop
            {
                continue;
            }

            let text_len = cur_text.len();
            let assump_len = cur_assumptions.len();
            cur_text.push_str(&choice.notation);
            let now_verifying = ordered.len() < expansion_cap && *write_checks_left > 0;
            if now_verifying {
                cur_assumptions.extend(choice.assumptions.iter().cloned());
            }

            self.dfs_expand(
                next_pos,
                total_budget,
                max_budget,
                next_rem,
                choice.last_consonant_sound,
                choice.last_consonant_doubled,
                letters,
                canonical_runes,
                toggled_mask,
                velar_prune_rule,
                expansion_cap,
                probe_cap,
                choices_by_pos,
                min_cost_suffix,
                cur_text,
                cur_assumptions,
                leaf_cache,
                ordered,
                probes,
                prev_best,
                prev_probes,
                nodes_left,
                write_checks_left,
                probe_nodes_left,
                truncated,
                buf_a,
                buf_b,
            );

            cur_text.truncate(text_len);
            cur_assumptions.truncate(assump_len);

            let still_verify = ordered.len() < expansion_cap && *write_checks_left > 0;
            let still_probe = probes.len() < probe_cap && *probe_nodes_left > 0;
            if (*nodes_left == 0 && !still_verify) || (!still_verify && !still_probe) {
                let has_rem_sibling = choices_by_pos[pos][ci + 1..].iter().any(|c| {
                    let np = pos + c.consume_letters;
                    c.cost <= rem_budget
                        && np <= choices_by_pos.len()
                        && rem_budget - c.cost >= min_cost_suffix[np]
                });
                if has_rem_sibling || total_budget < max_budget {
                    *truncated = true;
                }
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
                && !(rule.left.len() == 1
                    && matches!(rule.left[0], SegmentPattern::Boundary(Boundary::Word))
                    && pos != 0)
                && !(rule.right.len() == 1
                    && matches!(rule.right[0], SegmentPattern::Boundary(Boundary::Word))
                    && pos + rep.len() != letters.len())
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
                } else {
                    for seq in self.invert_match_to_sounds(rule) {
                        let all_valid_in_context = seq.len() > 1
                            || !self.proposed_only_without_phon_context(&seq[0].id, &next_sounds);
                        if all_valid_in_context {
                            raw_sequences.push((rep.len(), seq));
                        }
                    }
                }
            } else if let RuleAction::Replace(SegmentReplacement::Sounds(rep_sounds)) = &rule.action
                && !rep_sounds.is_empty()
                && pos + rep_sounds.len() <= letters.len()
                && rep_sounds
                    .iter()
                    .enumerate()
                    .all(|(k, sid)| letters[pos + k].sounds.iter().any(|s| s == sid))
            {
                for mut seq in self.invert_match_to_sounds(rule) {
                    if rule.mode == RuleMode::Always {
                        for s in &mut seq {
                            s.assumptions.clear();
                        }
                    }
                    raw_sequences.push((rep_sounds.len(), seq));
                }
            }
        }

        let prev_is_vowel = pos > 0 && self.is_vowel_letter(letters[pos - 1]);
        let geminate_collapse_always =
            self.phon_has_always_gemination && self.ortho_has_always_geminate;
        let same_as_prev = pos > 0 && letters[pos - 1].id == letters[pos].id;
        let same_as_adjacent = geminate_collapse_always
            && (same_as_prev
                || letters
                    .get(pos + 1)
                    .is_some_and(|n| n.id == letters[pos].id));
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
                last_cons_doubled: false,
                omitted_nasal: None,
            }];
            let slot_allow_direct_double = if consume_len > 1 {
                pos > 0
            } else {
                allow_direct_double
            };
            for (slot_idx, base_seg) in seq.iter().enumerate() {
                let slot_opts = self.expand_sound_slot(
                    base_seg,
                    &slot_right[slot_idx],
                    slot_allow_direct_double && slot_idx == 0,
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
                            last_cons_doubled: opt.last_cons_doubled,
                            omitted_nasal,
                        });
                    }
                }
                expanded_seqs = next_expanded;
            }

            let same_digraph_as_prev = consume_len > 1
                && pos >= consume_len
                && (0..consume_len)
                    .all(|k| letters[pos - consume_len + k].id == letters[pos + k].id);

            let prev_is_nasal = pos > 0
                && letters[pos - 1]
                    .sounds
                    .iter()
                    .any(|s| self.nasal_sound_ids.contains(s.as_str()));
            let cur_is_stop = letters[pos].sounds.iter().any(|sid| {
                self.sounds_by_id
                    .get(sid.as_str())
                    .is_some_and(|sdef| sdef.manner == Some(Manner::Stop))
            });

            for item in expanded_seqs {
                let starts_with_velar_stop = first_is_velar_stop && item.omitted_nasal.is_none();
                let key = (consume_len, item.notation.clone());
                match by_key.get(&key) {
                    Some(prev) if prev.cost <= item.cost => {}
                    _ => {
                        by_key.insert(
                            key,
                            ChoiceMeta {
                                cost: item.cost,
                                assumptions: item.assumptions.clone(),
                                first_cons: item.first_cons,
                                last_cons: item.last_cons,
                                last_cons_doubled: item.last_cons_doubled,
                                starts_with_omitted_nasal: item.omitted_nasal,
                                starts_with_velar_stop,
                            },
                        );
                    }
                }
                let boundary_needed = (geminate_collapse_always
                    && (same_as_prev || same_digraph_as_prev))
                    || (prev_is_nasal && cur_is_stop);
                if boundary_needed
                    && item.omitted_nasal.is_none()
                    && item.first_cons.is_some()
                    && let Some(elem_not) = self.element_boundary_notation
                {
                    let mut bound_not = String::with_capacity(elem_not.len() + item.notation.len());
                    bound_not.push_str(elem_not);
                    bound_not.push_str(&item.notation);
                    let bound_cost =
                        if geminate_collapse_always && (same_as_prev || same_digraph_as_prev) {
                            item.cost + 2
                        } else {
                            item.cost + 3
                        };
                    let bound_key = (consume_len, bound_not);
                    match by_key.get(&bound_key) {
                        Some(prev) if prev.cost <= bound_cost => {}
                        _ => {
                            by_key.insert(
                                bound_key,
                                ChoiceMeta {
                                    cost: bound_cost,
                                    assumptions: item.assumptions,
                                    first_cons: None,
                                    last_cons: item.last_cons,
                                    last_cons_doubled: item.last_cons_doubled,
                                    starts_with_omitted_nasal: None,
                                    starts_with_velar_stop: false,
                                },
                            );
                        }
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
                last_consonant_doubled: meta.last_cons_doubled,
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
        let mut record =
            |notation: String,
             step_cost: usize,
             assumps: Vec<String>,
             first_cons: Option<&'a str>,
             last_cons: Option<&'a str>,
             last_cons_doubled: bool,
             omitted: Option<&'a str>| match results.get(&notation) {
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
                            last_cons_doubled,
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

            for &((sid, len, nasal), notation) in &self.notations {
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
                record(
                    notation.to_owned(),
                    step_cost,
                    assumps,
                    None,
                    None,
                    false,
                    None,
                );
            }
        } else {
            let gem_ortho = self.consonant_geminate_rule();
            let gem_phon = self.phonology_gemination_rule();
            let has_gem_rules = gem_ortho.is_some() && gem_phon.is_some();

            let mut stem_variants: Vec<(String, usize, Vec<String>, &'a str, bool)> = Vec::new();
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
                    false,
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
                        true,
                    ));
                }
            };

            for &(sid, base_not) in &self.base_notations {
                if sid == base.id {
                    push_stem(
                        base_not,
                        0,
                        Vec::new(),
                        allow_direct_double,
                        sdef.id.as_str(),
                    );
                }
            }
            for (src_sid, rule_id) in self.phon_replace_sources(&base.id, right_sound_ids) {
                for &(sid, src_not) in &self.base_notations {
                    if sid == src_sid {
                        push_stem(
                            src_not,
                            1,
                            vec![rule_id.to_owned()],
                            allow_phon_source_double,
                            src_sid,
                        );
                    }
                }
            }

            let omitted_nasals = if allow_nasal_before {
                self.omitted_nasals_before(sdef, disabled_rules)
            } else {
                Vec::new()
            };

            for (stem, stem_cost, stem_assumps, stem_sid, stem_doubled) in stem_variants {
                record(
                    stem.clone(),
                    stem_cost,
                    stem_assumps.clone(),
                    Some(stem_sid),
                    Some(stem_sid),
                    stem_doubled,
                    None,
                );
                for (nasal_sid, del_rule_id, place_penalty) in &omitted_nasals {
                    for &(sid, nasal_not) in &self.base_notations {
                        if sid != *nasal_sid {
                            continue;
                        }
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
                            stem_doubled,
                            Some(*nasal_sid),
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
            {
                self.invert_match_to_sounds(rule).into_iter().any(|seq| {
                    !seq.is_empty()
                        && seq.iter().all(|seg| {
                            self.sounds_by_id
                                .get(seg.id.as_str())
                                .is_some_and(|s| s.class == SoundClass::Vowel)
                        })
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

    fn invert_match_to_sounds(&self, rule: &'a RuleDef) -> Vec<Vec<InvSound>> {
        let mut seqs: Vec<Vec<InvSound>> = vec![Vec::with_capacity(rule.r#match.len())];
        for (idx, pat) in rule.r#match.iter().enumerate() {
            let SegmentPattern::Spec(spec) = pat else {
                return Vec::new();
            };
            if spec.sound.is_empty() {
                return Vec::new();
            }
            let mut next_seqs = Vec::with_capacity(seqs.len() * spec.sound.len());
            for sound_id in &spec.sound {
                let Some(def) = self.sounds_by_id.get(sound_id.as_str()).copied() else {
                    continue;
                };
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
                for prefix in &seqs {
                    let mut extended = prefix.clone();
                    extended.push(InvSound {
                        id: def.id.clone(),
                        length,
                        nasal,
                        assumptions: assump.clone(),
                    });
                    next_seqs.push(extended);
                }
            }
            if next_seqs.is_empty() {
                return Vec::new();
            }
            seqs = next_seqs;
        }
        seqs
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
        let mut saw_any = false;
        for &(sid, n) in &self.base_notations {
            if sid == sound_id {
                saw_any = true;
                if !self.proposed_notations.contains(n) {
                    return false;
                }
            }
        }
        if !saw_any {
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
        // `eld.nasal-stop` drops `m` and `n` before non-velar stops, and drops `m` before velar
        // stops (`n` before velars assimilates to `ŋ` via `gem.velar-nasal`). Homorganic pairs
        // (`m`+`p`/`b`, `n`+`t`/`d`) have penalty 0 while heterorganic pairs (`m`+`t`/`d`/`k`/`g`,
        // `n`+`p`/`b`) have penalty 1 so homorganic restorations rank ahead.
        if right_sdef.manner != Some(Manner::Stop) {
            return Vec::new();
        }
        let right_is_velar = matches!(right_sdef.place, Some(Place::Velar | Place::Labiovelar));
        let velar_src = self.velar_assimilation.map(|(src, _, _)| src);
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
                    if right_is_velar && velar_src == Some(s.id.as_str()) {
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

#[allow(clippy::too_many_arguments)]
fn rank_word_candidates(
    inverter: &Inverter<'_>,
    letters: &[&LetterDef],
    rune_key: &RuneKey,
    canonical_runes: &str,
    expanded: &[ExpandedCandidate],
    probes: &[String],
    lexicon: Option<&dyn Lexicon>,
    max_candidates: usize,
) -> (Vec<Candidate>, bool) {
    let alphabet = inverter.alphabet;
    let phon_id = inverter.phon.id.as_str();
    let language = inverter.phon.language.as_str();

    struct RankedEntry {
        weight: u32,
        prior: usize,
        candidate: Candidate,
    }

    let mut ranked: Vec<RankedEntry> = Vec::with_capacity(expanded.len());
    let mut covered_folded: BTreeSet<String> = BTreeSet::new();
    let mut extra_truncated = false;

    if let Some(lex) = lexicon {
        let mut expanded_info: BTreeMap<&str, (usize, &Vec<String>)> = BTreeMap::new();
        for item in expanded {
            expanded_info
                .entry(item.text.as_str())
                .or_insert((item.prior_cost, &item.assumptions));
        }

        let rk_hits = lex.by_rune_key(rune_key);
        let mut seen_rk_entries: BTreeSet<(String, Option<String>)> = BTreeSet::new();
        for hit in rk_hits {
            let norm_text = normalize_candidate_text(&hit.candidate);
            let folded = fold_lookup_key(alphabet, phon_id, &hit.candidate);
            let (prior, assumps) = expanded_info
                .get(folded.as_str())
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

        let mut query_refs: Vec<&str> = Vec::with_capacity(expanded.len() + probes.len());
        for item in expanded {
            let t = item.text.as_str();
            if covered_folded.is_empty() || !covered_folded.contains(t) {
                query_refs.push(t);
            }
        }
        for p in probes {
            if covered_folded.is_empty() || !covered_folded.contains(p.as_str()) {
                query_refs.push(p.as_str());
            }
        }
        if !query_refs.is_empty() {
            let known_hits = lex.known(language, &query_refs);
            if !known_hits.is_empty() {
                struct PendingUnexpanded {
                    norm_text: String,
                    folded: String,
                    hit: LexiconHit,
                }
                let mut seen_known: BTreeSet<(String, Option<String>)> = BTreeSet::new();
                let mut unexpanded: Vec<PendingUnexpanded> = Vec::new();

                for hit in known_hits {
                    let norm_text = normalize_candidate_text(&hit.candidate);
                    let folded = fold_lookup_key(alphabet, phon_id, &hit.candidate);
                    if covered_folded.contains(&folded) {
                        continue;
                    }
                    if let Some((prior, assumps)) = expanded_info.get(folded.as_str()) {
                        if seen_known.insert((norm_text.clone(), Some(hit.entry_id.clone()))) {
                            let source = CandidateSource::Known;
                            let score = compute_display_score(source, hit.weight, *prior);
                            ranked.push(RankedEntry {
                                weight: hit.weight,
                                prior: *prior,
                                candidate: Candidate {
                                    text: norm_text,
                                    entry_id: Some(hit.entry_id),
                                    detail: hit.detail,
                                    source,
                                    score,
                                    assumptions: (*assumps).clone(),
                                },
                            });
                        }
                    } else if seen_known.insert((norm_text.clone(), Some(hit.entry_id.clone()))) {
                        unexpanded.push(PendingUnexpanded {
                            norm_text,
                            folded,
                            hit,
                        });
                    }
                }

                if unexpanded.len() > MAX_EXTRA_LEXICON_HITS {
                    extra_truncated = true;
                }
                unexpanded.sort_by(|a, b| {
                    b.hit
                        .weight
                        .cmp(&a.hit.weight)
                        .then_with(|| a.norm_text.cmp(&b.norm_text))
                        .then_with(|| a.hit.entry_id.cmp(&b.hit.entry_id))
                });
                for pending in unexpanded.into_iter().take(MAX_EXTRA_LEXICON_HITS) {
                    if covered_folded.contains(&pending.folded) {
                        continue;
                    }
                    if let Some((prior, assumps)) = inverter.verify_and_score_unexpanded(
                        &pending.norm_text,
                        letters,
                        canonical_runes,
                    ) {
                        let source = CandidateSource::Known;
                        let score = compute_display_score(source, pending.hit.weight, prior);
                        ranked.push(RankedEntry {
                            weight: pending.hit.weight,
                            prior,
                            candidate: Candidate {
                                text: pending.norm_text,
                                entry_id: Some(pending.hit.entry_id),
                                detail: pending.hit.detail,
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
    }

    for item in expanded {
        if !covered_folded.is_empty() && covered_folded.contains(item.text.as_str()) {
            continue;
        }
        let source = CandidateSource::Unknown;
        let score = compute_display_score(source, 0, item.prior_cost);
        ranked.push(RankedEntry {
            weight: 0,
            prior: item.prior_cost,
            candidate: Candidate {
                text: item.text.clone(),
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

    let truncated = extra_truncated || ranked.len() > max_candidates;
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

fn push_mode_set<'a>(
    out: &mut Vec<BTreeSet<&'a str>>,
    disabled: &BTreeSet<&'a str>,
    ambiguous_pairs: &[(&'a str, &'a RuleDef)],
    enabled_indices: &[usize],
) {
    let mut set = disabled.clone();
    for (idx, (def_id, v)) in ambiguous_pairs.iter().enumerate() {
        if enabled_indices.contains(&idx) {
            set.insert(*def_id);
        } else {
            set.insert(v.id.as_str());
        }
    }
    out.push(set);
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

#[derive(Clone, Copy, PartialEq, Eq)]
struct FastFeatures {
    height: Option<VowelHeight>,
    backness: Option<VowelBackness>,
    round: Option<YesNo>,
    length: Option<SegmentLength>,
    nasal: Option<YesNo>,
    place: Option<Place>,
    manner: Option<Manner>,
    voice: Option<YesNo>,
}

impl FastFeatures {
    const fn from_set(f: &FeatureSet) -> Self {
        Self {
            height: f.height,
            backness: f.backness,
            round: f.round,
            length: f.length,
            nasal: f.nasal,
            place: f.place,
            manner: f.manner,
            voice: f.voice,
        }
    }

    const fn from_sound(s: &SoundDef) -> Self {
        Self {
            height: s.height,
            backness: s.backness,
            round: s.round,
            length: s.length,
            nasal: s.nasal,
            place: s.place,
            manner: s.manner,
            voice: s.voice,
        }
    }

    fn apply_overrides(&mut self, ov: &Self) {
        if ov.height.is_some() {
            self.height = ov.height;
        }
        if ov.backness.is_some() {
            self.backness = ov.backness;
        }
        if ov.round.is_some() {
            self.round = ov.round;
        }
        if ov.length.is_some() {
            self.length = ov.length;
        }
        if ov.nasal.is_some() {
            self.nasal = ov.nasal;
        }
        if ov.place.is_some() {
            self.place = ov.place;
        }
        if ov.manner.is_some() {
            self.manner = ov.manner;
        }
        if ov.voice.is_some() {
            self.voice = ov.voice;
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FastSeg {
    Sound {
        id: u16,
        class: SoundClass,
        features: FastFeatures,
    },
    Boundary(Boundary),
    Letter {
        id: u16,
    },
    Separator(Separator),
}

struct FastSegToken {
    bytes: Vec<u8>,
    seg: FastSeg,
}

struct FastFlatSpec {
    sound: Vec<u16>,
    letter: Vec<u16>,
    boundary: Vec<Boundary>,
    class: Vec<SoundClass>,
    height: Vec<VowelHeight>,
    backness: Vec<VowelBackness>,
    round: Vec<YesNo>,
    length: Vec<SegmentLength>,
    nasal: Vec<YesNo>,
    place: Vec<Place>,
    manner: Vec<Manner>,
    voice: Vec<YesNo>,
    same_as: Option<u8>,
}

enum FastFlatPat {
    Boundary(Boundary),
    Spec(Box<FastFlatSpec>),
}

struct FastSpec {
    flat: FastFlatSpec,
    any_of: Vec<FastFlatPat>,
}

enum FastPat {
    Boundary(Boundary),
    Spec(Box<FastSpec>),
}

enum FastReplacement {
    Sounds(Vec<(u16, SoundClass, FastFeatures)>),
    Letters(Vec<u16>),
    Separator(Separator),
    FromLetterTable,
}

enum FastAction {
    Delete,
    Set(FastFeatures),
    Merge(FastFeatures),
    Replace(FastReplacement),
    InsertBefore(FastReplacement),
    InsertAfter(FastReplacement),
}

struct FastRule {
    mode: RuleMode,
    left: Vec<FastPat>,
    r#match: Vec<FastPat>,
    right: Vec<FastPat>,
    skip_if_word_has: Vec<u16>,
    action: FastAction,
}

struct FastEngine<'a> {
    phon_id: &'a str,
    normalise_subs: Vec<(&'a str, Option<&'a str>)>,
    seg_tokens: Vec<FastSegToken>,
    by_first_byte: [Vec<usize>; 256],
    sound_to_idx: BTreeMap<&'a str, u16>,
    sound_defaults: Vec<(SoundClass, FastFeatures)>,
    sound_to_letter: Vec<Option<u16>>,
    letter_char_bytes: Vec<Option<&'a [u8]>>,
    phon_rules: Vec<FastRule>,
    ortho_rules: Vec<FastRule>,
}

impl<'a> FastEngine<'a> {
    fn new(
        all_sounds: &'a [SoundDef],
        phon: &'a PhonologyProfile,
        ortho: &'a OrthographyProfile,
        script: &'a ScriptFile,
    ) -> Result<Self, AlphabetError> {
        let mut sound_to_idx: BTreeMap<&str, u16> = BTreeMap::new();
        let mut sound_defaults: Vec<(SoundClass, FastFeatures)> =
            Vec::with_capacity(all_sounds.len());
        for (idx, s) in all_sounds.iter().enumerate() {
            let idx_u16 = u16::try_from(idx).map_err(|_| AlphabetError::RulePack {
                detail: format!("sound inventory exceeds u16 index at '{}'", s.id),
            })?;
            sound_to_idx.insert(s.id.as_str(), idx_u16);
            sound_defaults.push((s.class, FastFeatures::from_sound(s)));
        }

        let mut letter_to_idx: BTreeMap<&str, u16> = BTreeMap::new();
        let mut letter_char_bytes: Vec<Option<&'a [u8]>> = Vec::with_capacity(script.letter.len());
        for (idx, l) in script.letter.iter().enumerate() {
            let idx_u16 = u16::try_from(idx).map_err(|_| AlphabetError::RulePack {
                detail: format!(
                    "script '{}' exceeds u16 letter index at '{}'",
                    script.id, l.id
                ),
            })?;
            letter_to_idx.insert(l.id.as_str(), idx_u16);
            letter_char_bytes.push(l.char.as_deref().map(str::as_bytes));
        }

        let mut sound_to_letter: Vec<Option<u16>> = vec![None; sound_defaults.len()];
        for disputed_pass in [false, true] {
            for l in &script.letter {
                if l.disputed == disputed_pass
                    && let Some(&lid) = letter_to_idx.get(l.id.as_str())
                {
                    for snd in &l.sounds {
                        if let Some(&sid) = sound_to_idx.get(snd.as_str()) {
                            let slot = &mut sound_to_letter[usize::from(sid)];
                            if slot.is_none() {
                                *slot = Some(lid);
                            }
                        }
                    }
                }
            }
        }

        let mut seg_pairs: Vec<(usize, String, FastSeg)> = Vec::with_capacity(phon.segment.len());
        for seg in &phon.segment {
            let char_len = seg.notation.chars().count();
            let kind = match seg.sound.as_str() {
                "#" => FastSeg::Boundary(Boundary::Word),
                "+" => FastSeg::Boundary(Boundary::Element),
                sid => {
                    if let Some(&s_idx) = sound_to_idx.get(sid) {
                        let (class, mut features) = sound_defaults[usize::from(s_idx)];
                        if let Some(ov) = seg.features.as_ref() {
                            features.apply_overrides(&FastFeatures::from_set(ov));
                        }
                        FastSeg::Sound {
                            id: s_idx,
                            class,
                            features,
                        }
                    } else {
                        continue;
                    }
                }
            };
            seg_pairs.push((char_len, seg.notation.clone(), kind));
        }
        seg_pairs.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.len().cmp(&a.1.len()))
                .then_with(|| a.1.cmp(&b.1))
        });

        let mut seg_tokens = Vec::with_capacity(seg_pairs.len());
        let mut by_first_byte: [Vec<usize>; 256] = std::array::from_fn(|_| Vec::new());
        for (idx, (_, notation, seg)) in seg_pairs.into_iter().enumerate() {
            let bytes = notation.into_bytes();
            if let Some(&b0) = bytes.first() {
                by_first_byte[usize::from(b0)].push(idx);
            }
            seg_tokens.push(FastSegToken { bytes, seg });
        }

        let normalise_subs: Vec<(&'a str, Option<&'a str>)> = phon
            .normalise
            .substitutions
            .iter()
            .filter(|sub| {
                !sub.from.is_empty()
                    && sub
                        .from
                        .as_bytes()
                        .first()
                        .is_some_and(|&b| !by_first_byte[usize::from(b)].is_empty())
            })
            .map(|sub| (sub.from.as_str(), sub.only_if_absent.as_deref()))
            .collect();

        let phon_rules = phon
            .rule
            .iter()
            .map(|r| compile_fast_rule(r, &sound_to_idx, &letter_to_idx, &sound_defaults))
            .collect::<Result<Vec<_>, _>>()?;
        let ortho_rules = ortho
            .rule
            .iter()
            .map(|r| compile_fast_rule(r, &sound_to_idx, &letter_to_idx, &sound_defaults))
            .collect::<Result<Vec<_>, _>>()?;

        Ok(Self {
            phon_id: phon.id.as_str(),
            normalise_subs,
            seg_tokens,
            by_first_byte,
            sound_to_idx,
            sound_defaults,
            sound_to_letter,
            letter_char_bytes,
            phon_rules,
            ortho_rules,
        })
    }

    fn writes_back(
        &self,
        alphabet: &Alphabet,
        candidate_text: &str,
        toggled_mask: &[bool],
        canonical_runes: &str,
        buf_a: &mut Vec<FastSeg>,
        buf_b: &mut Vec<FastSeg>,
    ) -> bool {
        buf_a.clear();
        let needs_sub = self.normalise_subs.iter().any(|&(from, only_if)| {
            candidate_text.contains(from)
                && only_if.is_none_or(|absent| !candidate_text.contains(absent))
        });
        if needs_sub {
            let Ok(segmented) = alphabet.normalise_and_segment(self.phon_id, candidate_text) else {
                return false;
            };
            for seg in segmented.segments {
                match seg.kind {
                    SegmentKind::Boundary(b) => buf_a.push(FastSeg::Boundary(b)),
                    SegmentKind::Sound {
                        id,
                        class,
                        features,
                    } => {
                        let Some(&s_idx) = self.sound_to_idx.get(id.as_str()) else {
                            return false;
                        };
                        buf_a.push(FastSeg::Sound {
                            id: s_idx,
                            class,
                            features: FastFeatures::from_set(&features),
                        });
                    }
                    SegmentKind::Letter { .. } | SegmentKind::Separator(_) => return false,
                }
            }
        } else {
            let mut rest = candidate_text.as_bytes();
            while !rest.is_empty() {
                let b0 = rest[0];
                let mut matched_len = None;
                for &tok_idx in &self.by_first_byte[usize::from(b0)] {
                    let tok = &self.seg_tokens[tok_idx];
                    if rest.starts_with(&tok.bytes) {
                        buf_a.push(tok.seg);
                        matched_len = Some(tok.bytes.len());
                        break;
                    }
                }
                let Some(len) = matched_len else {
                    return false;
                };
                rest = &rest[len..];
            }
        }

        for rule in &self.phon_rules {
            if matches!(rule.mode, RuleMode::Always | RuleMode::Default) {
                self.apply_fast_rule(rule, buf_a, buf_b);
            }
        }
        for (idx, rule) in self.ortho_rules.iter().enumerate() {
            let toggled = toggled_mask.get(idx).copied().unwrap_or(false);
            let active = match rule.mode {
                RuleMode::Always => true,
                RuleMode::Default => !toggled,
                RuleMode::Variant => toggled,
            };
            if active {
                self.apply_fast_rule(rule, buf_a, buf_b);
            }
        }

        let canon_bytes = canonical_runes.as_bytes();
        let mut pos = 0usize;
        for &seg in buf_a.iter() {
            match seg {
                FastSeg::Letter { id } => {
                    let Some(Some(ch_bytes)) = self.letter_char_bytes.get(usize::from(id)) else {
                        return false;
                    };
                    if !canon_bytes[pos..].starts_with(ch_bytes) {
                        return false;
                    }
                    pos += ch_bytes.len();
                }
                FastSeg::Boundary(Boundary::Element) => {}
                FastSeg::Boundary(Boundary::Word)
                | FastSeg::Separator(_)
                | FastSeg::Sound { .. } => return false,
            }
        }
        pos == canon_bytes.len()
    }

    fn apply_fast_rule(&self, rule: &FastRule, buf_a: &mut Vec<FastSeg>, buf_b: &mut Vec<FastSeg>) {
        let match_len = rule.r#match.len();
        if match_len == 0 || buf_a.len() < match_len {
            return;
        }
        let mut pos = 0usize;
        let mut first_match = None;
        while pos + match_len <= buf_a.len() {
            if fast_rule_matches_at(buf_a, pos, rule)
                && !fast_word_has_skipped_sound(buf_a, pos, &rule.skip_if_word_has)
            {
                first_match = Some(pos);
                break;
            }
            pos += 1;
        }
        let Some(first) = first_match else {
            return;
        };

        buf_b.clear();
        buf_b.extend_from_slice(&buf_a[..first]);
        let mut cursor = first;
        while cursor + match_len <= buf_a.len() {
            if fast_rule_matches_at(buf_a, cursor, rule)
                && !fast_word_has_skipped_sound(buf_a, cursor, &rule.skip_if_word_has)
            {
                self.push_fast_action(&rule.action, &buf_a[cursor..cursor + match_len], buf_b);
                cursor += match_len;
            } else {
                buf_b.push(buf_a[cursor]);
                cursor += 1;
            }
        }
        if cursor < buf_a.len() {
            buf_b.extend_from_slice(&buf_a[cursor..]);
        }
        std::mem::swap(buf_a, buf_b);
    }

    fn push_fast_action(&self, action: &FastAction, matched: &[FastSeg], out: &mut Vec<FastSeg>) {
        match action {
            FastAction::Delete => {}
            FastAction::Set(ov) => {
                for &seg in matched {
                    if let FastSeg::Sound {
                        id,
                        class,
                        mut features,
                    } = seg
                    {
                        features.apply_overrides(ov);
                        out.push(FastSeg::Sound {
                            id,
                            class,
                            features,
                        });
                    }
                }
            }
            FastAction::Merge(ov) => {
                if let Some(FastSeg::Sound {
                    id,
                    class,
                    mut features,
                }) = matched.first().copied()
                {
                    features.apply_overrides(ov);
                    out.push(FastSeg::Sound {
                        id,
                        class,
                        features,
                    });
                }
            }
            FastAction::Replace(rep) => self.push_fast_replacement(rep, matched, out),
            FastAction::InsertBefore(rep) => {
                self.push_fast_replacement(rep, matched, out);
                out.extend_from_slice(matched);
            }
            FastAction::InsertAfter(rep) => {
                out.extend_from_slice(matched);
                self.push_fast_replacement(rep, matched, out);
            }
        }
    }

    fn push_fast_replacement(
        &self,
        rep: &FastReplacement,
        matched: &[FastSeg],
        out: &mut Vec<FastSeg>,
    ) {
        match rep {
            FastReplacement::Sounds(entries) => {
                let carried = if matched.len() == 1 && entries.len() == 1 {
                    match matched[0] {
                        FastSeg::Sound {
                            id,
                            class,
                            features,
                        } => Some((
                            class,
                            features,
                            self.sound_defaults.get(usize::from(id)).map(|(_, d)| *d),
                        )),
                        _ => None,
                    }
                } else {
                    None
                };
                for &(id, class, mut features) in entries {
                    if let Some((m_class, m_feats, m_def)) = carried
                        && m_class == class
                    {
                        let def_len = m_def.and_then(|d| d.length);
                        if m_feats.length.is_some() && m_feats.length != def_len {
                            features.length = m_feats.length;
                        }
                        let def_nasal = m_def.and_then(|d| d.nasal);
                        if m_class == SoundClass::Vowel
                            && m_feats.nasal.is_some()
                            && m_feats.nasal != def_nasal
                        {
                            features.nasal = m_feats.nasal;
                        }
                    }
                    out.push(FastSeg::Sound {
                        id,
                        class,
                        features,
                    });
                }
            }
            FastReplacement::Letters(ids) => {
                for &id in ids {
                    out.push(FastSeg::Letter { id });
                }
            }
            FastReplacement::Separator(sep) => out.push(FastSeg::Separator(*sep)),
            FastReplacement::FromLetterTable => {
                for &seg in matched {
                    if let FastSeg::Sound { id, .. } = seg
                        && let Some(Some(lid)) = self.sound_to_letter.get(usize::from(id))
                    {
                        out.push(FastSeg::Letter { id: *lid });
                    }
                }
            }
        }
    }
}

fn compile_fast_rule(
    rule: &RuleDef,
    sound_to_idx: &BTreeMap<&str, u16>,
    letter_to_idx: &BTreeMap<&str, u16>,
    sound_defaults: &[(SoundClass, FastFeatures)],
) -> Result<FastRule, AlphabetError> {
    let compile_rep = |rep: &SegmentReplacement| -> Result<FastReplacement, AlphabetError> {
        match rep {
            SegmentReplacement::Sounds(sids) => {
                let mut entries = Vec::with_capacity(sids.len());
                for sid in sids {
                    let &id =
                        sound_to_idx
                            .get(sid.as_str())
                            .ok_or_else(|| AlphabetError::RulePack {
                                detail: format!(
                                    "rule '{}' replacement references unknown sound '{}'",
                                    rule.id, sid
                                ),
                            })?;
                    let &(class, feats) = sound_defaults.get(usize::from(id)).ok_or_else(|| {
                        AlphabetError::RulePack {
                            detail: format!("unknown sound index for '{}'", sid),
                        }
                    })?;
                    entries.push((id, class, feats));
                }
                Ok(FastReplacement::Sounds(entries))
            }
            SegmentReplacement::Letters(lids) => {
                let mut ids = Vec::with_capacity(lids.len());
                for lid in lids {
                    let id = letter_to_idx.get(lid.as_str()).copied().ok_or_else(|| {
                        AlphabetError::RulePack {
                            detail: format!(
                                "rule '{}' replacement references unknown letter '{}'",
                                rule.id, lid
                            ),
                        }
                    })?;
                    ids.push(id);
                }
                Ok(FastReplacement::Letters(ids))
            }
            SegmentReplacement::Separator(sep) => Ok(FastReplacement::Separator(*sep)),
            SegmentReplacement::FromLetterTable(_) => Ok(FastReplacement::FromLetterTable),
        }
    };
    let action = match &rule.action {
        RuleAction::Delete => FastAction::Delete,
        RuleAction::Set(f) => FastAction::Set(FastFeatures::from_set(f)),
        RuleAction::Merge(f) => FastAction::Merge(FastFeatures::from_set(f)),
        RuleAction::Replace(rep) => FastAction::Replace(compile_rep(rep)?),
        RuleAction::InsertBefore(rep) => FastAction::InsertBefore(compile_rep(rep)?),
        RuleAction::InsertAfter(rep) => FastAction::InsertAfter(compile_rep(rep)?),
    };
    let skip_if_word_has = rule
        .skip_if_word_has
        .iter()
        .filter_map(|sid| sound_to_idx.get(sid.as_str()).copied())
        .collect();
    Ok(FastRule {
        mode: rule.mode,
        left: rule
            .left
            .iter()
            .map(|p| compile_fast_pat(p, sound_to_idx, letter_to_idx))
            .collect(),
        r#match: rule
            .r#match
            .iter()
            .map(|p| compile_fast_pat(p, sound_to_idx, letter_to_idx))
            .collect(),
        right: rule
            .right
            .iter()
            .map(|p| compile_fast_pat(p, sound_to_idx, letter_to_idx))
            .collect(),
        skip_if_word_has,
        action,
    })
}

fn compile_fast_pat(
    pat: &SegmentPattern,
    sound_to_idx: &BTreeMap<&str, u16>,
    letter_to_idx: &BTreeMap<&str, u16>,
) -> FastPat {
    match pat {
        SegmentPattern::Boundary(b) => FastPat::Boundary(*b),
        SegmentPattern::Spec(spec) => {
            let flat = compile_fast_spec_fields(spec, sound_to_idx, letter_to_idx);
            let any_of = spec
                .any_of
                .iter()
                .map(|sub| match sub {
                    FlatSegmentPattern::Boundary(b) => FastFlatPat::Boundary(*b),
                    FlatSegmentPattern::Spec(fsp) => FastFlatPat::Spec(Box::new(
                        compile_flat_spec_fields(fsp, sound_to_idx, letter_to_idx),
                    )),
                })
                .collect();
            FastPat::Spec(Box::new(FastSpec { flat, any_of }))
        }
    }
}

fn compile_fast_spec_fields(
    spec: &SegmentPatternSpec,
    sound_to_idx: &BTreeMap<&str, u16>,
    letter_to_idx: &BTreeMap<&str, u16>,
) -> FastFlatSpec {
    FastFlatSpec {
        sound: spec
            .sound
            .iter()
            .filter_map(|s| sound_to_idx.get(s.as_str()).copied())
            .collect(),
        letter: spec
            .letter
            .iter()
            .filter_map(|l| letter_to_idx.get(l.as_str()).copied())
            .collect(),
        boundary: spec.boundary.clone(),
        class: spec.class.clone(),
        height: spec.height.clone(),
        backness: spec.backness.clone(),
        round: spec.round.clone(),
        length: spec.length.clone(),
        nasal: spec.nasal.clone(),
        place: spec.place.clone(),
        manner: spec.manner.clone(),
        voice: spec.voice.clone(),
        same_as: spec.same_as,
    }
}

fn compile_flat_spec_fields(
    spec: &FlatSegmentPatternSpec,
    sound_to_idx: &BTreeMap<&str, u16>,
    letter_to_idx: &BTreeMap<&str, u16>,
) -> FastFlatSpec {
    FastFlatSpec {
        sound: spec
            .sound
            .iter()
            .filter_map(|s| sound_to_idx.get(s.as_str()).copied())
            .collect(),
        letter: spec
            .letter
            .iter()
            .filter_map(|l| letter_to_idx.get(l.as_str()).copied())
            .collect(),
        boundary: spec.boundary.clone(),
        class: spec.class.clone(),
        height: spec.height.clone(),
        backness: spec.backness.clone(),
        round: spec.round.clone(),
        length: spec.length.clone(),
        nasal: spec.nasal.clone(),
        place: spec.place.clone(),
        manner: spec.manner.clone(),
        voice: spec.voice.clone(),
        same_as: spec.same_as,
    }
}

fn fast_word_has_skipped_sound(segs: &[FastSeg], pos: usize, skip_sounds: &[u16]) -> bool {
    if skip_sounds.is_empty() {
        return false;
    }
    let mut start = pos;
    while start > 0 && !matches!(segs[start - 1], FastSeg::Boundary(Boundary::Word)) {
        start -= 1;
    }
    let mut end = pos;
    while end < segs.len() && !matches!(segs[end], FastSeg::Boundary(Boundary::Word)) {
        end += 1;
    }
    segs[start..end].iter().any(|seg| match *seg {
        FastSeg::Sound { id, .. } => skip_sounds.contains(&id),
        _ => false,
    })
}

fn fast_rule_matches_at(segs: &[FastSeg], pos: usize, rule: &FastRule) -> bool {
    let match_len = rule.r#match.len();
    if pos + match_len > segs.len() {
        return false;
    }
    let left_len = rule.left.len();
    let right_len = rule.right.len();
    let candidate = &segs[pos..pos + match_len];
    for (i, pat) in rule.r#match.iter().enumerate() {
        if !fast_matches_pat(pat, candidate[i], candidate) {
            return false;
        }
    }
    if pos < left_len {
        if !(left_len == 1 && pos == 0 && matches!(rule.left[0], FastPat::Boundary(Boundary::Word)))
        {
            return false;
        }
    } else {
        for (i, pat) in rule.left.iter().enumerate() {
            if !fast_matches_pat(pat, segs[pos - left_len + i], candidate) {
                return false;
            }
        }
    }
    if pos + match_len + right_len > segs.len() {
        if !(right_len == 1
            && pos + match_len == segs.len()
            && matches!(rule.right[0], FastPat::Boundary(Boundary::Word)))
        {
            return false;
        }
    } else {
        for (i, pat) in rule.right.iter().enumerate() {
            if !fast_matches_pat(pat, segs[pos + match_len + i], candidate) {
                return false;
            }
        }
    }
    true
}

fn fast_matches_pat(pat: &FastPat, seg: FastSeg, candidate: &[FastSeg]) -> bool {
    match pat {
        FastPat::Boundary(b) => matches!(seg, FastSeg::Boundary(sb) if sb == *b),
        FastPat::Spec(spec) => {
            fast_matches_flat_spec(&spec.flat, seg, candidate)
                && (spec.any_of.is_empty()
                    || spec.any_of.iter().any(|sub| match sub {
                        FastFlatPat::Boundary(b) => {
                            matches!(seg, FastSeg::Boundary(sb) if sb == *b)
                        }
                        FastFlatPat::Spec(fsp) => fast_matches_flat_spec(fsp, seg, candidate),
                    }))
        }
    }
}

fn fast_matches_flat_spec(spec: &FastFlatSpec, seg: FastSeg, candidate: &[FastSeg]) -> bool {
    if !spec.sound.is_empty()
        && !matches!(seg, FastSeg::Sound { id, .. } if spec.sound.contains(&id))
    {
        return false;
    }
    if !spec.letter.is_empty()
        && !matches!(seg, FastSeg::Letter { id } if spec.letter.contains(&id))
    {
        return false;
    }
    if !spec.boundary.is_empty()
        && !matches!(seg, FastSeg::Boundary(b) if spec.boundary.contains(&b))
    {
        return false;
    }
    if !spec.class.is_empty()
        && !matches!(seg, FastSeg::Sound { class, .. } if spec.class.contains(&class))
    {
        return false;
    }
    if !spec.height.is_empty()
        || !spec.backness.is_empty()
        || !spec.round.is_empty()
        || !spec.length.is_empty()
        || !spec.nasal.is_empty()
        || !spec.place.is_empty()
        || !spec.manner.is_empty()
        || !spec.voice.is_empty()
    {
        let FastSeg::Sound { features, .. } = seg else {
            return false;
        };
        if !fast_opt_in(features.height, &spec.height)
            || !fast_opt_in(features.backness, &spec.backness)
            || !fast_opt_in(features.round, &spec.round)
            || !fast_opt_in(features.length, &spec.length)
            || !fast_opt_in(features.nasal, &spec.nasal)
            || !fast_opt_in(features.place, &spec.place)
            || !fast_opt_in(features.manner, &spec.manner)
            || !fast_opt_in(features.voice, &spec.voice)
        {
            return false;
        }
    }
    if let Some(target_idx) = spec.same_as {
        let Some(&target) = candidate.get(usize::from(target_idx)) else {
            return false;
        };
        if seg != target {
            return false;
        }
    }
    true
}

fn fast_opt_in<T: PartialEq>(actual: Option<T>, allowed: &[T]) -> bool {
    allowed.is_empty() || actual.is_some_and(|v| allowed.contains(&v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{RuleCheck, RuleStatus};
    use crate::writer::WriteRequest;

    fn run_fast_with_write_parity(
        alpha: &Alphabet,
        phon: &PhonologyProfile,
        ortho: &OrthographyProfile,
        script: &ScriptFile,
        word: &str,
        expected_runes: &str,
        toggled_mask: &[bool],
    ) -> bool {
        let fast = FastEngine::new(alpha.sounds(), phon, ortho, script).unwrap();
        let mut buf_a = Vec::new();
        let mut buf_b = Vec::new();
        fast.writes_back(
            alpha,
            word,
            toggled_mask,
            expected_runes,
            &mut buf_a,
            &mut buf_b,
        )
    }

    #[test]
    fn fast_engine_matches_writer_on_random_words_and_skips_variant_phonology_rules() {
        let alpha = Alphabet::builtin();
        let pairing = alpha
            .pairings()
            .iter()
            .find(|p| p.id == "gem-pro.elder-futhark")
            .unwrap();
        let phon = alpha
            .phonology_profiles()
            .iter()
            .find(|p| p.id == pairing.phonology.id)
            .unwrap();
        let ortho = alpha
            .orthography_profiles()
            .iter()
            .find(|o| o.id == pairing.orthography.id)
            .unwrap();
        let script = alpha
            .payload()
            .scripts
            .iter()
            .find(|s| s.id == ortho.script)
            .unwrap();
        let fast = FastEngine::new(alpha.sounds(), phon, ortho, script).unwrap();
        let mut buf_a = Vec::new();
        let mut buf_b = Vec::new();

        // Deterministic PRNG over the full Proto-Germanic unit set (including nasal vowels,
        // overlong `ǫ̂`, clusters `nk`/`ng`/`nd`/`mb`, and diphthongs) checking parity with
        // `Alphabet::write` across the main rendering and every alternative toggle mask.
        let units = [
            "a", "ā", "ą", "e", "ē", "ē₂", "i", "ī", "į", "į̄", "ō", "ô", "ǭ", "ǫ̂", "u", "ū", "ų",
            "ai", "au", "eu", "iu", "nk", "ng", "nd", "mb", "þ", "hw", "kw", "gw", "h", "f", "p",
            "t", "k", "b", "d", "g", "s", "z", "m", "n", "l", "r", "j", "w",
        ];
        let mut state: u64 = 0x5EED_CAFE_BEEF_1234;
        let empty_mask = vec![false; ortho.rule.len()];
        for _ in 0..160 {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let len = 1 + ((state >> 32) as usize % 8);
            let mut word = String::new();
            for _ in 0..len {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                let idx = ((state >> 32) as usize) % units.len();
                word.push_str(units[idx]);
            }
            let rendered = alpha
                .write(&WriteRequest {
                    text: &word,
                    pairing: "gem-pro.elder-futhark",
                    separator: Some(Separator::None),
                    direction: None,
                    max_alternatives: 16,
                    trace: false,
                })
                .unwrap();
            assert!(
                fast.writes_back(
                    alpha,
                    &word,
                    &empty_mask,
                    &rendered.text,
                    &mut buf_a,
                    &mut buf_b
                ),
                "FastEngine disagreed with Alphabet::write primary output for {word:?} -> {:?}",
                rendered.text
            );
            for alt in &rendered.alternatives {
                let alt_mask: Vec<bool> = ortho
                    .rule
                    .iter()
                    .map(|r| alt.toggled.iter().any(|t| t.rule == r.id))
                    .collect();
                assert!(
                    fast.writes_back(alpha, &word, &alt_mask, &alt.text, &mut buf_a, &mut buf_b),
                    "FastEngine disagreed with Alphabet::write alternative {:?} for {word:?} -> {:?}",
                    alt.toggled,
                    alt.text
                );
            }
            assert!(
                !fast.writes_back(
                    alpha,
                    &word,
                    &empty_mask,
                    &format!("{}ᚠ", rendered.text),
                    &mut buf_a,
                    &mut buf_b
                ),
                "FastEngine spuriously accepted extra rune for {word:?}"
            );
        }

        // Verify a `Variant` phonology rule is skipped just like `apply_rules(..., &empty_toggles)`
        // in `Alphabet::write`.
        let mut variant_phon = phon.clone();
        variant_phon.rule.push(RuleDef {
            id: "gem.variant-a-to-o".to_owned(),
            stage: RuleStage::Phonology,
            note: "Inactive variant test rule turning a into o.".to_owned(),
            warning: None,
            left: Vec::new(),
            r#match: vec![SegmentPattern::Spec(Box::new(SegmentPatternSpec {
                sound: vec!["a".to_owned()],
                ..SegmentPatternSpec::default()
            }))],
            right: Vec::new(),
            action: RuleAction::Replace(SegmentReplacement::Sounds(vec!["o".to_owned()])),
            mode: RuleMode::Variant,
            replaces: None,
            skip_if_word_has: Vec::new(),
            status: RuleStatus::Convention,
            status_note: None,
            check: RuleCheck::Pending,
            sources: Vec::new(),
            examples: Vec::new(),
            read: Vec::new(),
            since: Some("1.0.0".to_owned()),
        });

        let segs = alpha
            .normalise_and_segment(&variant_phon.id, "ana")
            .unwrap();
        let lookup = RuleLookup::with_script(alpha.sounds(), script);
        let empty_toggles = BTreeSet::new();
        let (phon_out, _) = apply_rules(
            &variant_phon.rule,
            segs.segments,
            &lookup,
            &empty_toggles,
            false,
        )
        .unwrap();
        let (ortho_out, _) =
            apply_rules(&ortho.rule, phon_out, &lookup, &empty_toggles, false).unwrap();
        let real_runes: String = ortho_out
            .iter()
            .filter_map(|s| match &s.kind {
                SegmentKind::Letter { id } => script
                    .letter
                    .iter()
                    .find(|l| l.id == *id)
                    .and_then(|l| l.char.as_deref()),
                _ => None,
            })
            .collect();
        assert_eq!(real_runes, "ᚨᚾᚨ");

        assert!(run_fast_with_write_parity(
            alpha,
            &variant_phon,
            ortho,
            script,
            "ana",
            "ᚨᚾᚨ",
            &empty_mask,
        ));
        assert!(!run_fast_with_write_parity(
            alpha,
            &variant_phon,
            ortho,
            script,
            "ana",
            "ᛟᚾᛟ",
            &empty_mask,
        ));
    }

    #[test]
    fn compile_fast_rule_errors_on_unresolved_replacement() {
        let alpha = Alphabet::builtin();
        let script = &alpha.payload().scripts[0];
        let mut sound_to_idx = BTreeMap::new();
        let mut sound_defaults = Vec::new();
        for (idx, s) in alpha.sounds().iter().enumerate() {
            sound_to_idx.insert(s.id.as_str(), idx as u16);
            sound_defaults.push((s.class, FastFeatures::from_sound(s)));
        }
        let letter_to_idx: BTreeMap<&str, u16> = crate::model::map_of(
            script
                .letter
                .iter()
                .enumerate()
                .map(|(idx, l)| (l.id.as_str(), idx as u16)),
        );

        let bad_sound_rule = RuleDef {
            id: "test.bad-sound".to_owned(),
            stage: RuleStage::Cluster,
            note: "bad sound".to_owned(),
            warning: None,
            left: Vec::new(),
            r#match: Vec::new(),
            right: Vec::new(),
            action: RuleAction::Replace(SegmentReplacement::Sounds(vec![
                "no-such-sound".to_owned(),
            ])),
            mode: RuleMode::Always,
            replaces: None,
            skip_if_word_has: Vec::new(),
            status: RuleStatus::Convention,
            status_note: None,
            check: RuleCheck::Pending,
            sources: Vec::new(),
            examples: Vec::new(),
            read: Vec::new(),
            since: None,
        };
        assert!(matches!(
            compile_fast_rule(
                &bad_sound_rule,
                &sound_to_idx,
                &letter_to_idx,
                &sound_defaults
            ),
            Err(AlphabetError::RulePack { .. })
        ));

        let bad_letter_rule = RuleDef {
            id: "test.bad-letter".to_owned(),
            stage: RuleStage::Letter,
            note: "bad letter".to_owned(),
            warning: None,
            left: Vec::new(),
            r#match: Vec::new(),
            right: Vec::new(),
            action: RuleAction::Replace(SegmentReplacement::Letters(vec![
                "elder.missing".to_owned(),
            ])),
            mode: RuleMode::Always,
            replaces: None,
            skip_if_word_has: Vec::new(),
            status: RuleStatus::Convention,
            status_note: None,
            check: RuleCheck::Pending,
            sources: Vec::new(),
            examples: Vec::new(),
            read: Vec::new(),
            since: None,
        };
        assert!(matches!(
            compile_fast_rule(
                &bad_letter_rule,
                &sound_to_idx,
                &letter_to_idx,
                &sound_defaults
            ),
            Err(AlphabetError::RulePack { .. })
        ));
    }
}
