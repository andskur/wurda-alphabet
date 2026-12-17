//! Runic reader turning Unicode runes into transliteration, rune keys, and ranked candidates.

use std::collections::{BTreeMap, BTreeSet};

use crate::Alphabet;
use crate::error::{AlphabetError, Span};
use crate::model::{
    LetterDef, OrthographyProfile, PhonologyProfile, RuleAction, RuleDef, RuleStage, ScriptFile,
    SegmentLength, SegmentPattern, SegmentReplacement, SoundClass, SoundDef, YesNo,
};
use crate::rules::{matches_pattern, segment_from_sound_def};
use crate::runekey::RuneKey;
use crate::translit::{ScriptCharTarget, ScriptTransliterator};
use crate::writer::{PairingRef, Warning, WarningKind};

/// Maximum number of space/separator-delimited runic words accepted by [`Alphabet::read`].
pub(crate) const MAX_READ_WORDS: usize = 16;

/// Maximum number of runic characters in a single word accepted by [`Alphabet::read`].
pub(crate) const MAX_RUNES_PER_WORD: usize = 64;

/// Maximum number of candidates returned per word by [`Alphabet::read`].
pub(crate) const MAX_CANDIDATES_LIMIT: u8 = 50;

/// Maximum number of distinct candidate spellings expanded per word before truncation.
pub(crate) const MAX_EXPANSION_CANDIDATES: usize = 500;

/// Safety bound on DFS search steps per budget iteration to prevent combinatorial blowup.
const MAX_SEARCH_NODES_PER_BUDGET: usize = 50_000;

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
    /// Candidate spelling in the pairing's phonology notation.
    pub text: String,
    /// Optional matched lexicon entry identifier.
    pub entry_id: Option<String>,
    /// Optional gloss or grammatical detail from the lexicon.
    pub detail: Option<String>,
    /// Provenance tier used for primary ranking.
    pub source: CandidateSource,
    /// Deterministic integer ranking score (higher ranks first).
    pub score: u32,
    /// Rule IDs whose inversions were applied to reach this candidate.
    pub assumptions: Vec<String>,
}

/// Caller-implemented lexicon lookup interface used to verify and rank candidates.
///
/// Implementations must be pure in memory with no engine-side I/O assumptions.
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

/// Executes the full runic reading pipeline for `req` against `alphabet`.
struct ParsedWord<'a> {
    runes: String,
    transliteration: String,
    letters: Vec<(&'a LetterDef, Span)>,
}

/// Executes the full runic reading pipeline for `req` against `alphabet`.
pub(crate) fn read(
    alphabet: &Alphabet,
    req: &ReadRequest<'_>,
    lexicon: Option<&dyn Lexicon>,
) -> Result<Reading, AlphabetError> {
    if req.max_candidates > MAX_CANDIDATES_LIMIT {
        return Err(AlphabetError::InputTooLong {
            field: "max_candidates".to_owned(),
            limit: usize::from(MAX_CANDIDATES_LIMIT),
        });
    }

    let max_raw_chars = MAX_READ_WORDS * MAX_RUNES_PER_WORD * 2 + MAX_READ_WORDS;
    if req.runes.chars().count() > max_raw_chars {
        return Err(AlphabetError::InputTooLong {
            field: "runes".to_owned(),
            limit: MAX_READ_WORDS * MAX_RUNES_PER_WORD,
        });
    }

    let Some(pairing_id) = req.pairing else {
        let script = resolve_default_script(alphabet, req.runes)?;
        let transliterator = alphabet.transliterator(&script.id)?;
        let (full_tr, parsed_words) = parse_runic_words(req.runes, script, transliterator)?;
        let warnings = collect_read_warnings(&parsed_words, None);
        let _ = parsed_words;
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
    let inverter = Inverter::new(alphabet.sounds(), script, phon, ortho);

    let mut words = Vec::with_capacity(parsed_words.len());
    for parsed in parsed_words {
        let rune_key = RuneKey::from_parts(&ortho.id, major, &parsed.transliteration);
        let letter_refs: Vec<&LetterDef> = parsed.letters.iter().map(|(def, _)| *def).collect();

        let (expanded, expansion_truncated) = inverter.expand_word(&letter_refs);
        let (candidates, cap_truncated) = rank_word_candidates(
            &rune_key,
            &phon.language,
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
    for script in scripts {
        if let Ok(tr) = alphabet.transliterator(&script.id)
            && runes.chars().all(|ch| tr.char_target(ch).is_some())
        {
            return Ok(script);
        }
    }
    Err(AlphabetError::UnknownScript {
        id: "<unspecified>".to_owned(),
    })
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
            ScriptCharTarget::Letter { id, output, .. } => {
                full_tr.push_str(output);
                let def = letter_by_id.get(id.as_str()).copied().ok_or_else(|| {
                    AlphabetError::RulePack {
                        detail: format!("unknown letter '{id}' in script '{}'", script.id),
                    }
                })?;
                cur_runes.push(ch);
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
struct PositionChoice {
    consume_letters: usize,
    notation: String,
    cost: usize,
    assumptions: Vec<String>,
}

#[derive(Debug, Clone)]
struct InvSound {
    id: String,
    length: SegmentLength,
    nasal: YesNo,
    assumptions: Vec<String>,
}

struct Inverter<'a> {
    sounds_by_id: BTreeMap<&'a str, &'a SoundDef>,
    all_sounds: &'a [SoundDef],
    ortho: &'a OrthographyProfile,
    phon: &'a PhonologyProfile,
    notations: BTreeMap<(&'a str, SegmentLength, YesNo), &'a str>,
    base_notations: BTreeMap<&'a str, &'a str>,
    proposed_notations: BTreeSet<&'a str>,
}

impl<'a> Inverter<'a> {
    fn new(
        all_sounds: &'a [SoundDef],
        _script: &'a ScriptFile,
        phon: &'a PhonologyProfile,
        ortho: &'a OrthographyProfile,
    ) -> Self {
        let sounds_by_id: BTreeMap<&str, &SoundDef> =
            all_sounds.iter().map(|s| (s.id.as_str(), s)).collect();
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
            sounds_by_id,
            all_sounds,
            ortho,
            phon,
            notations,
            base_notations,
            proposed_notations,
        }
    }

    fn expand_word(&self, letters: &[&'a LetterDef]) -> (Vec<ExpandedCandidate>, bool) {
        let n = letters.len();
        let mut choices_by_pos: Vec<Vec<PositionChoice>> = Vec::with_capacity(n);
        for pos in 0..n {
            choices_by_pos.push(self.choices_at(letters, pos));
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
        let mut ordered: Vec<ExpandedCandidate> = Vec::new();
        let mut truncated = false;

        let mut cur_text = String::new();
        let mut cur_assumptions: Vec<String> = Vec::new();

        for budget in min_total..=max_budget {
            let mut nodes_left = MAX_SEARCH_NODES_PER_BUDGET;
            self.dfs_expand(
                0,
                budget,
                budget,
                &choices_by_pos,
                &min_cost_suffix,
                &mut cur_text,
                &mut cur_assumptions,
                &mut seen,
                &mut ordered,
                &mut nodes_left,
                &mut truncated,
            );
            if ordered.len() >= MAX_EXPANSION_CANDIDATES || truncated {
                break;
            }
        }

        (ordered, truncated)
    }

    #[allow(clippy::too_many_arguments)]
    fn dfs_expand(
        &self,
        pos: usize,
        total_budget: usize,
        rem_budget: usize,
        choices_by_pos: &[Vec<PositionChoice>],
        min_cost_suffix: &[usize],
        cur_text: &mut String,
        cur_assumptions: &mut Vec<String>,
        seen: &mut BTreeSet<String>,
        ordered: &mut Vec<ExpandedCandidate>,
        nodes_left: &mut usize,
        truncated: &mut bool,
    ) {
        if ordered.len() >= MAX_EXPANSION_CANDIDATES {
            *truncated = true;
            return;
        }
        if *nodes_left == 0 {
            *truncated = true;
            return;
        }
        *nodes_left -= 1;

        if rem_budget < min_cost_suffix[pos] {
            return;
        }

        if pos == choices_by_pos.len() {
            if rem_budget == 0 && seen.insert(cur_text.clone()) {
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
                if ordered.len() >= MAX_EXPANSION_CANDIDATES {
                    *truncated = true;
                }
            }
            return;
        }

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
            let text_len = cur_text.len();
            let assump_len = cur_assumptions.len();
            cur_text.push_str(&choice.notation);
            cur_assumptions.extend(choice.assumptions.iter().cloned());

            self.dfs_expand(
                next_pos,
                total_budget,
                next_rem,
                choices_by_pos,
                min_cost_suffix,
                cur_text,
                cur_assumptions,
                seen,
                ordered,
                nodes_left,
                truncated,
            );

            cur_text.truncate(text_len);
            cur_assumptions.truncate(assump_len);

            if ordered.len() >= MAX_EXPANSION_CANDIDATES || *truncated {
                return;
            }
        }
    }

    fn choices_at(&self, letters: &[&'a LetterDef], pos: usize) -> Vec<PositionChoice> {
        let mut by_key: BTreeMap<(usize, String), (usize, Vec<String>)> = BTreeMap::new();
        let next_sounds: Vec<&str> = letters
            .get(pos + 1)
            .map(|next| self.direct_sound_ids(next))
            .unwrap_or_default();

        // 1. Collect letter-to-sound-sequence interpretations (letter table + explicit rules + `read`).
        let mut raw_sequences: Vec<(usize, Vec<InvSound>)> = Vec::new();
        for sid in &letters[pos].sounds {
            if let Some(seg) = self.default_inv_sound(sid, Vec::new()) {
                raw_sequences.push((1, vec![seg]));
            }
        }
        for rule in &self.ortho.rule {
            if matches!(rule.stage, RuleStage::Separator) {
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
                    // Only split a letter into a sound that depends on a following context (such as
                    // `eld.ng-split` rewriting `ŋ` as `elder.naudiz`) when that sound is valid
                    // alone or followed by a matching phonology trigger.
                    let all_valid_in_context = seq.len() > 1
                        || !self.proposed_only_without_phon_context(&seq[0].id, &next_sounds);
                    if all_valid_in_context {
                        raw_sequences.push((rep.len(), seq));
                    }
                }
            }
        }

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

            let mut expanded_seqs: Vec<(String, usize, Vec<String>)> =
                vec![(String::new(), 0, Vec::new())];
            for (slot_idx, base_seg) in seq.iter().enumerate() {
                let slot_opts = self.expand_sound_slot(
                    base_seg,
                    &slot_right[slot_idx],
                    pos > 0 && slot_idx == 0,
                );
                let mut next_expanded =
                    Vec::with_capacity(expanded_seqs.len().saturating_mul(slot_opts.len()));
                for (prefix_str, prefix_cost, prefix_assumps) in &expanded_seqs {
                    for (opt_str, opt_cost, opt_assumps) in &slot_opts {
                        let mut combined_str =
                            String::with_capacity(prefix_str.len() + opt_str.len());
                        combined_str.push_str(prefix_str);
                        combined_str.push_str(opt_str);
                        let mut combined_assumps = prefix_assumps.clone();
                        let mut base_cost = 0usize;
                        for a in &base_seg.assumptions {
                            if !combined_assumps.contains(a) {
                                combined_assumps.push(a.clone());
                                base_cost += 1;
                            }
                        }
                        for a in opt_assumps {
                            if !combined_assumps.contains(a) {
                                combined_assumps.push(a.clone());
                            }
                        }
                        next_expanded.push((
                            combined_str,
                            prefix_cost
                                .saturating_add(base_cost)
                                .saturating_add(*opt_cost),
                            combined_assumps,
                        ));
                    }
                }
                expanded_seqs = next_expanded;
            }

            for (notation, cost, assumps) in expanded_seqs {
                let key = (consume_len, notation);
                match by_key.get(&key) {
                    Some((prev_cost, _)) if *prev_cost <= cost => {}
                    _ => {
                        by_key.insert(key, (cost, assumps));
                    }
                }
            }
        }

        let mut out: Vec<PositionChoice> = by_key
            .into_iter()
            .map(
                |((consume_letters, notation), (cost, assumptions))| PositionChoice {
                    consume_letters,
                    notation,
                    cost,
                    assumptions,
                },
            )
            .collect();
        out.sort_by(|a, b| {
            a.cost
                .cmp(&b.cost)
                .then_with(|| a.notation.cmp(&b.notation))
                .then_with(|| a.consume_letters.cmp(&b.consume_letters))
        });
        out
    }

    fn expand_sound_slot(
        &self,
        base: &InvSound,
        right_sound_ids: &[&str],
        allow_non_initial_cluster: bool,
    ) -> Vec<(String, usize, Vec<String>)> {
        let mut results: BTreeMap<String, (usize, Vec<String>)> = BTreeMap::new();
        let mut record = |notation: String, step_cost: usize, assumps: Vec<String>| match results
            .get(&notation)
        {
            Some((prev_cost, _)) if *prev_cost <= step_cost => {}
            _ => {
                results.insert(notation, (step_cost, assumps));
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
                if len != base.length {
                    if let Some(rule_id) = can_lengthen {
                        assumps.push(rule_id.to_owned());
                    } else {
                        continue;
                    }
                }
                if nasal != base.nasal {
                    if nasal == YesNo::Yes {
                        if let Some(rule_id) = can_nasalize {
                            assumps.push(rule_id.to_owned());
                        } else {
                            continue;
                        }
                    } else {
                        continue;
                    }
                }
                let step_cost = assumps.len()
                    + if self.proposed_notations.contains(notation) {
                        3
                    } else {
                        0
                    };
                record(notation.to_owned(), step_cost, assumps);
            }
        } else {
            let gem_ortho = self.consonant_geminate_rule();
            let gem_phon = self.phonology_gemination_rule();
            let can_double = allow_non_initial_cluster && gem_ortho.is_some() && gem_phon.is_some();

            // Collect stem spellings (direct consonant + inverted phonology replace sources),
            // each with optional consonant doubling (`eld.geminate` + `gem.gemination`).
            let mut stem_variants: Vec<(String, usize, Vec<String>)> = Vec::new();
            let mut push_stem_and_double =
                |not_str: &str, base_cost: usize, base_assumps: Vec<String>| {
                    let prop_cost = if self.proposed_notations.contains(not_str) {
                        3
                    } else {
                        0
                    };
                    stem_variants.push((
                        not_str.to_owned(),
                        prop_cost + base_cost,
                        base_assumps.clone(),
                    ));
                    if can_double {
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
                        // Consonant doubling is one orthography ambiguity step (`eld.geminate` +
                        // deterministic phonology gemination to double letters).
                        stem_variants.push((doubled, prop_cost + base_cost + 1, a));
                    }
                };

            if let Some(base_not) = self.base_notations.get(base.id.as_str()).copied() {
                push_stem_and_double(base_not, 0, Vec::new());
            }
            for (src_sid, rule_id) in self.phon_replace_sources(&base.id, right_sound_ids) {
                if let Some(src_not) = self.base_notations.get(src_sid).copied() {
                    push_stem_and_double(src_not, 1, vec![rule_id.to_owned()]);
                }
            }

            // Invert deleted nasal rules (`eld.nasal-stop`) when this sound matches right context.
            let omitted_nasals = if allow_non_initial_cluster {
                self.omitted_nasals_before(sdef)
            } else {
                Vec::new()
            };

            for (stem, stem_cost, stem_assumps) in stem_variants {
                record(stem.clone(), stem_cost, stem_assumps.clone());
                for (nasal_sid, del_rule_id) in &omitted_nasals {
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
                        record(prefixed, stem_cost + 1 + prop_cost, a);
                    }
                }
            }
        }

        results
            .into_iter()
            .map(|(notation, (penalty, assumps))| (notation, penalty, assumps))
            .collect()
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

    fn omitted_nasals_before(&self, right_sdef: &SoundDef) -> Vec<(&'a str, &'a str)> {
        let right_seg = segment_from_sound_def(right_sdef);
        let mut out = Vec::new();
        for rule in &self.ortho.rule {
            if matches!(rule.action, RuleAction::Delete)
                && rule.r#match.len() == 1
                && let Some(right_pat) = rule.right.first()
                && matches_pattern(right_pat, &right_seg, &[])
            {
                for s in self.all_sounds {
                    let s_seg = segment_from_sound_def(s);
                    if matches_pattern(&rule.r#match[0], &s_seg, &[]) {
                        out.push((s.id.as_str(), rule.id.as_str()));
                    }
                }
            }
        }
        out
    }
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
    rune_key: &RuneKey,
    language: &str,
    expanded: &[ExpandedCandidate],
    lexicon: Option<&dyn Lexicon>,
    max_candidates: usize,
) -> (Vec<Candidate>, bool) {
    let mut expanded_info: BTreeMap<&str, (usize, &Vec<String>)> = BTreeMap::new();
    for item in expanded {
        expanded_info
            .entry(item.text.as_str())
            .or_insert((item.prior_cost, &item.assumptions));
    }

    let mut ranked: Vec<(usize, Candidate)> = Vec::new();
    let mut covered_texts: BTreeSet<String> = BTreeSet::new();

    if let Some(lex) = lexicon {
        let rk_hits = lex.by_rune_key(rune_key);
        let mut seen_rk_entries: BTreeSet<(String, Option<String>)> = BTreeSet::new();
        for hit in rk_hits {
            let bare = hit.candidate.trim_start_matches('*');
            let (prior, assumps) = expanded_info
                .get(bare)
                .map(|(p, a)| (*p, (*a).clone()))
                .unwrap_or_else(|| (0, Vec::new()));
            if seen_rk_entries.insert((hit.candidate.clone(), Some(hit.entry_id.clone()))) {
                covered_texts.insert(bare.to_owned());
                let source = CandidateSource::RuneKey(hit.kind);
                let score = compute_score(source, hit.weight, prior);
                ranked.push((
                    prior,
                    Candidate {
                        text: hit.candidate,
                        entry_id: Some(hit.entry_id),
                        detail: hit.detail,
                        source,
                        score,
                        assumptions: assumps,
                    },
                ));
            }
        }

        let query_refs: Vec<&str> = expanded
            .iter()
            .map(|item| item.text.as_str())
            .filter(|t| !covered_texts.contains(*t))
            .collect();
        if !query_refs.is_empty() {
            let known_hits = lex.known(language, &query_refs);
            let mut seen_known: BTreeSet<(String, Option<String>)> = BTreeSet::new();
            for hit in known_hits {
                let bare = hit.candidate.trim_start_matches('*');
                if covered_texts.contains(bare) {
                    continue;
                }
                if let Some((prior, assumps)) = expanded_info.get(bare)
                    && seen_known.insert((hit.candidate.clone(), Some(hit.entry_id.clone())))
                {
                    let source = CandidateSource::Known;
                    let score = compute_score(source, hit.weight, *prior);
                    ranked.push((
                        *prior,
                        Candidate {
                            text: hit.candidate,
                            entry_id: Some(hit.entry_id),
                            detail: hit.detail,
                            source,
                            score,
                            assumptions: (*assumps).clone(),
                        },
                    ));
                }
            }
            for (_, hit_cand) in ranked.iter() {
                if hit_cand.source == CandidateSource::Known {
                    covered_texts.insert(hit_cand.text.trim_start_matches('*').to_owned());
                }
            }
        }
    }

    for item in expanded {
        if covered_texts.contains(item.text.as_str()) {
            continue;
        }
        let source = CandidateSource::Unknown;
        let score = compute_score(source, 0, item.prior_cost);
        ranked.push((
            item.prior_cost,
            Candidate {
                text: item.text.clone(),
                entry_id: None,
                detail: None,
                source,
                score,
                assumptions: item.assumptions.clone(),
            },
        ));
    }

    ranked.sort_by(|(prior_a, a), (prior_b, b)| {
        source_tier(b.source)
            .cmp(&source_tier(a.source))
            .then_with(|| b.score.cmp(&a.score))
            .then_with(|| prior_a.cmp(prior_b))
            .then_with(|| a.text.cmp(&b.text))
            .then_with(|| a.entry_id.cmp(&b.entry_id))
    });

    let truncated = ranked.len() > max_candidates;
    let out: Vec<Candidate> = ranked
        .into_iter()
        .take(max_candidates)
        .map(|(_, c)| c)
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

fn compute_score(source: CandidateSource, weight: u32, assumptions_len: usize) -> u32 {
    let base: u32 = match source {
        CandidateSource::RuneKey(HitKind::InscriptionReading) => 4_000_000,
        CandidateSource::RuneKey(HitKind::Lemma) => 3_000_000,
        CandidateSource::RuneKey(HitKind::Form) => 2_000_000,
        CandidateSource::Known => 1_000_000,
        CandidateSource::Unknown => 100_000,
    };
    let bounded_weight = weight.min(900_000);
    let penalty = u32::try_from(assumptions_len)
        .unwrap_or(u32::MAX)
        .min(99_999);
    base.saturating_add(bounded_weight).saturating_sub(penalty)
}
