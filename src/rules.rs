//! Deterministic segment-level rule engine for phonology and orthography stages.

use std::collections::{BTreeMap, BTreeSet};

use crate::error::{AlphabetError, Span};
use crate::model::{
    Boundary, FeatureSet, FlatSegmentPattern, FlatSegmentPatternSpec, Manner, Place, RuleAction,
    RuleDef, RuleMode, RuleStage, ScriptFile, SegmentLength, SegmentPattern, SegmentReplacement,
    Separator, SoundClass, SoundDef, VowelBackness, VowelHeight, YesNo,
};

/// Processing stage recorded in a rule trace entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage {
    /// Input normalisation and substitution stage.
    Normalise,
    /// Input segmentation into shared sound inventory units.
    Segment,
    /// Phonological assimilation and gemination stage.
    Phonology,
    /// Orthographic feature adjustment stage.
    Feature,
    /// Orthographic cluster stage.
    Cluster,
    /// Orthographic letter table stage.
    Letter,
    /// Orthographic word separator stage.
    Separator,
}

impl From<RuleStage> for Stage {
    fn from(stage: RuleStage) -> Self {
        match stage {
            RuleStage::Phonology => Self::Phonology,
            RuleStage::Feature => Self::Feature,
            RuleStage::Cluster => Self::Cluster,
            RuleStage::Letter => Self::Letter,
            RuleStage::Separator => Self::Separator,
        }
    }
}

/// Canonical segment carried between normalisation, phonology, and orthography stages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SegmentKind {
    /// Sound from the shared inventory with resolved articulatory features.
    Sound {
        id: String,
        class: SoundClass,
        features: FeatureSet,
    },
    /// Word (`#`) or compound element (`+`) boundary.
    Boundary(Boundary),
    /// Target script letter identifier.
    Letter { id: String },
    /// Word separator emitted by an orthography separator rule.
    Separator(Separator),
}

/// Segment paired with its byte span in the caller's original input text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Segment {
    pub kind: SegmentKind,
    pub span: Span,
}

/// Single step in the deterministic rewrite trace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceStep {
    /// Pipeline stage in which the transformation occurred.
    pub stage: Stage,
    /// Identifier of the rule or normalisation step that fired.
    pub rule: String,
    /// Plain-English explanation of the rule or step.
    pub note: String,
    /// Formatted segment or input text before the transformation.
    pub before: String,
    /// Formatted segment or replacement text after the transformation.
    pub after: String,
    /// Byte span in the caller's original input text.
    pub span: Span,
}

/// Read-only symbol tables required when executing rules against segments.
pub(crate) struct RuleLookup<'a> {
    sounds: BTreeMap<&'a str, &'a SoundDef>,
    sound_to_letter: BTreeMap<&'a str, &'a str>,
}

impl<'a> RuleLookup<'a> {
    /// Builds lookup tables for phonology-only rules (no script letter table).
    pub(crate) fn phonology_only(sounds: &'a [SoundDef]) -> Self {
        Self {
            sounds: sounds.iter().map(|s| (s.id.as_str(), s)).collect(),
            sound_to_letter: BTreeMap::new(),
        }
    }

    /// Builds lookup tables for orthography rules targeting `script`.
    pub(crate) fn with_script(sounds: &'a [SoundDef], script: &'a ScriptFile) -> Self {
        let mut sound_to_letter: BTreeMap<&'a str, &'a str> = BTreeMap::new();
        // Prefer non-disputed letters in file order; keep disputed fallback only if needed.
        for disputed_pass in [false, true] {
            for letter in &script.letter {
                if letter.disputed == disputed_pass {
                    for snd in &letter.sounds {
                        sound_to_letter
                            .entry(snd.as_str())
                            .or_insert(letter.id.as_str());
                    }
                }
            }
        }
        Self {
            sounds: sounds.iter().map(|s| (s.id.as_str(), s)).collect(),
            sound_to_letter,
        }
    }
}

/// Copies any `Some` fields from `overrides` onto `base`.
pub(crate) fn apply_feature_overrides(base: &mut FeatureSet, overrides: &FeatureSet) {
    if overrides.height.is_some() {
        base.height = overrides.height;
    }
    if overrides.backness.is_some() {
        base.backness = overrides.backness;
    }
    if overrides.round.is_some() {
        base.round = overrides.round;
    }
    if overrides.length.is_some() {
        base.length = overrides.length;
    }
    if overrides.nasal.is_some() {
        base.nasal = overrides.nasal;
    }
    if overrides.place.is_some() {
        base.place = overrides.place;
    }
    if overrides.manner.is_some() {
        base.manner = overrides.manner;
    }
    if overrides.voice.is_some() {
        base.voice = overrides.voice;
    }
}

/// Computes the enclosing caller byte span for a non-empty slice of segments.
pub(crate) fn union_segment_spans(slice: &[Segment]) -> Span {
    let mut start = usize::MAX;
    let mut end = 0usize;
    for seg in slice {
        start = start.min(seg.span.start);
        end = end.max(seg.span.end);
    }
    if start == usize::MAX {
        Span::new(0, 0)
    } else {
        Span::new(start, end)
    }
}

/// Formats a segment slice deterministically for human-readable trace entries.
pub(crate) fn format_segments(segments: &[Segment], lookup: &RuleLookup<'_>) -> String {
    segments
        .iter()
        .map(|seg| format_single_segment(seg, lookup))
        .collect::<Vec<_>>()
        .join(" ")
}

fn format_single_segment(seg: &Segment, lookup: &RuleLookup<'_>) -> String {
    match &seg.kind {
        SegmentKind::Sound {
            id,
            class,
            features,
        } => {
            let def = lookup.sounds.get(id.as_str()).copied();
            let mut out = id.clone();
            if features.height != def.and_then(|d| d.height)
                && let Some(h) = features.height
            {
                out.push_str(":height=");
                out.push_str(height_str(h));
            }
            if features.backness != def.and_then(|d| d.backness)
                && let Some(b) = features.backness
            {
                out.push_str(":backness=");
                out.push_str(backness_str(b));
            }
            if features.round != def.and_then(|d| d.round)
                && let Some(r) = features.round
            {
                out.push_str(":round=");
                out.push_str(yes_no_str(r));
            }
            if features.length != def.and_then(|d| d.length)
                && let Some(len) = features.length
            {
                out.push(':');
                out.push_str(length_str(len));
            }
            if features.nasal != def.and_then(|d| d.nasal)
                && let Some(n) = features.nasal
            {
                if *class == SoundClass::Vowel && n == YesNo::Yes {
                    out.push_str(":nasal");
                } else {
                    out.push_str(":nasal=");
                    out.push_str(yes_no_str(n));
                }
            }
            if features.place != def.and_then(|d| d.place)
                && let Some(p) = features.place
            {
                out.push_str(":place=");
                out.push_str(place_str(p));
            }
            if features.manner != def.and_then(|d| d.manner)
                && let Some(m) = features.manner
            {
                out.push_str(":manner=");
                out.push_str(manner_str(m));
            }
            if features.voice != def.and_then(|d| d.voice)
                && let Some(v) = features.voice
            {
                out.push_str(":voice=");
                out.push_str(yes_no_str(v));
            }
            out
        }
        SegmentKind::Boundary(Boundary::Word) => "#".to_owned(),
        SegmentKind::Boundary(Boundary::Element) => "+".to_owned(),
        SegmentKind::Letter { id } => id.clone(),
        SegmentKind::Separator(sep) => match sep {
            Separator::None => "<none>".to_owned(),
            Separator::Space => "<space>".to_owned(),
            Separator::SingleDot => "᛫".to_owned(),
            Separator::DoubleDot => "᛬".to_owned(),
            Separator::Cross => "᛭".to_owned(),
        },
    }
}

const fn height_str(v: VowelHeight) -> &'static str {
    match v {
        VowelHeight::High => "high",
        VowelHeight::Mid => "mid",
        VowelHeight::Low => "low",
    }
}

const fn backness_str(v: VowelBackness) -> &'static str {
    match v {
        VowelBackness::Front => "front",
        VowelBackness::Central => "central",
        VowelBackness::Back => "back",
    }
}

const fn length_str(v: SegmentLength) -> &'static str {
    match v {
        SegmentLength::Short => "short",
        SegmentLength::Long => "long",
        SegmentLength::Overlong => "overlong",
    }
}

const fn place_str(v: Place) -> &'static str {
    match v {
        Place::Labial => "labial",
        Place::Dental => "dental",
        Place::Alveolar => "alveolar",
        Place::Palatal => "palatal",
        Place::Velar => "velar",
        Place::Labiovelar => "labiovelar",
    }
}

const fn manner_str(v: Manner) -> &'static str {
    match v {
        Manner::Stop => "stop",
        Manner::Fricative => "fricative",
        Manner::Nasal => "nasal",
        Manner::Lateral => "lateral",
        Manner::Rhotic => "rhotic",
        Manner::Approximant => "approximant",
    }
}

const fn yes_no_str(v: YesNo) -> &'static str {
    match v {
        YesNo::Yes => "yes",
        YesNo::No => "no",
    }
}

/// Returns whether `rule` is active under `toggled_ids`.
pub(crate) fn is_rule_active(rule: &RuleDef, toggled_ids: &BTreeSet<&str>) -> bool {
    match rule.mode {
        RuleMode::Always => true,
        RuleMode::Default => !toggled_ids.contains(rule.id.as_str()),
        RuleMode::Variant => toggled_ids.contains(rule.id.as_str()),
    }
}

/// Applies ordered rules with left/right context, non-overlapping left-to-right matching,
/// simultaneous rewrites per rule, span propagation, and optional trace output.
pub(crate) fn apply_rules(
    rules: &[RuleDef],
    mut segments: Vec<Segment>,
    lookup: &RuleLookup<'_>,
    toggled_ids: &BTreeSet<&str>,
    record_trace: bool,
) -> Result<(Vec<Segment>, Vec<TraceStep>), AlphabetError> {
    let mut trace = Vec::new();

    for rule in rules {
        if !is_rule_active(rule, toggled_ids) {
            continue;
        }
        let match_len = rule.r#match.len();
        if match_len == 0 || segments.len() < match_len {
            continue;
        }

        // Find all non-overlapping matches left-to-right on the sequence before this rule mutates it.
        let mut match_starts = Vec::new();
        let mut pos = 0usize;
        while pos + match_len <= segments.len() {
            if rule_matches_at(&segments, pos, rule)
                && !word_has_skipped_sound(&segments, pos, &rule.skip_if_word_has)
            {
                match_starts.push(pos);
                pos += match_len;
            } else {
                pos += 1;
            }
        }

        if match_starts.is_empty() {
            continue;
        }

        let mut next = Vec::with_capacity(segments.len());
        let mut cursor = 0usize;
        for start in match_starts {
            if cursor < start {
                next.extend_from_slice(&segments[cursor..start]);
            }
            let matched = &segments[start..start + match_len];
            let touched_span = union_segment_spans(matched);
            let emitted = apply_action(rule, matched, touched_span, lookup)?;
            if record_trace {
                trace.push(TraceStep {
                    stage: Stage::from(rule.stage),
                    rule: rule.id.clone(),
                    note: rule.note.clone(),
                    before: format_segments(matched, lookup),
                    after: format_segments(&emitted, lookup),
                    span: touched_span,
                });
            }
            next.extend(emitted);
            cursor = start + match_len;
        }
        if cursor < segments.len() {
            next.extend_from_slice(&segments[cursor..]);
        }

        segments = next;
    }

    Ok((segments, trace))
}

/// Ensures no unmapped `Sound` segments remain after all orthography rules complete.
pub(crate) fn ensure_all_mapped(
    profile_id: &str,
    segments: &[Segment],
) -> Result<(), AlphabetError> {
    for seg in segments {
        if let SegmentKind::Sound { id, .. } = &seg.kind {
            return Err(AlphabetError::UnmappedSound {
                sound: id.clone(),
                span: seg.span,
                profile: profile_id.to_owned(),
            });
        }
    }
    Ok(())
}

fn word_has_skipped_sound(segments: &[Segment], pos: usize, skip_sounds: &[String]) -> bool {
    if skip_sounds.is_empty() {
        return false;
    }
    let mut start = pos;
    while start > 0
        && !matches!(
            segments[start - 1].kind,
            SegmentKind::Boundary(Boundary::Word)
        )
    {
        start -= 1;
    }
    let mut end = pos;
    while end < segments.len()
        && !matches!(segments[end].kind, SegmentKind::Boundary(Boundary::Word))
    {
        end += 1;
    }
    segments[start..end].iter().any(|seg| match &seg.kind {
        SegmentKind::Sound { id, .. } => skip_sounds.iter().any(|s| s == id),
        _ => false,
    })
}

fn rule_matches_at(segments: &[Segment], pos: usize, rule: &RuleDef) -> bool {
    let match_len = rule.r#match.len();
    let left_len = rule.left.len();
    let right_len = rule.right.len();

    if pos + match_len > segments.len() {
        return false;
    }

    let candidate = &segments[pos..pos + match_len];

    let match_ok = rule
        .r#match
        .iter()
        .zip(candidate.iter())
        .all(|(pat, seg)| matches_pattern(pat, seg, candidate));
    if !match_ok {
        return false;
    }

    let left_ok = if pos < left_len {
        left_len == 1
            && pos == 0
            && matches!(rule.left[0], SegmentPattern::Boundary(Boundary::Word))
    } else {
        let left_slice = &segments[pos - left_len..pos];
        rule.left
            .iter()
            .zip(left_slice.iter())
            .all(|(pat, seg)| matches_pattern(pat, seg, candidate))
    };
    if !left_ok {
        return false;
    }

    if pos + match_len + right_len > segments.len() {
        right_len == 1
            && pos + match_len == segments.len()
            && matches!(rule.right[0], SegmentPattern::Boundary(Boundary::Word))
    } else {
        let right_slice = &segments[pos + match_len..pos + match_len + right_len];
        rule.right
            .iter()
            .zip(right_slice.iter())
            .all(|(pat, seg)| matches_pattern(pat, seg, candidate))
    }
}

/// Builds a synthetic [`Segment`] with default features from a [`SoundDef`].
pub(crate) fn segment_from_sound_def(def: &SoundDef) -> Segment {
    Segment {
        kind: SegmentKind::Sound {
            id: def.id.clone(),
            class: def.class,
            features: FeatureSet {
                height: def.height,
                backness: def.backness,
                round: def.round,
                length: def.length,
                nasal: def.nasal,
                place: def.place,
                manner: def.manner,
                voice: def.voice,
            },
        },
        span: Span::new(0, 0),
    }
}

pub(crate) fn matches_pattern(pat: &SegmentPattern, seg: &Segment, candidate: &[Segment]) -> bool {
    match pat {
        SegmentPattern::Boundary(b) => matches!(seg.kind, SegmentKind::Boundary(sb) if sb == *b),
        SegmentPattern::Spec(spec) => {
            matches_common_fields(
                &spec.sound,
                &spec.letter,
                &spec.boundary,
                &spec.class,
                &spec.height,
                &spec.backness,
                &spec.round,
                &spec.length,
                &spec.nasal,
                &spec.place,
                &spec.manner,
                &spec.voice,
                spec.same_as,
                seg,
                candidate,
            ) && (spec.any_of.is_empty()
                || spec
                    .any_of
                    .iter()
                    .any(|sub| matches_flat_pattern(sub, seg, candidate)))
        }
    }
}

fn matches_flat_pattern(pat: &FlatSegmentPattern, seg: &Segment, candidate: &[Segment]) -> bool {
    match pat {
        FlatSegmentPattern::Boundary(b) => {
            matches!(seg.kind, SegmentKind::Boundary(sb) if sb == *b)
        }
        FlatSegmentPattern::Spec(spec) => matches_flat_spec(spec, seg, candidate),
    }
}

fn matches_flat_spec(spec: &FlatSegmentPatternSpec, seg: &Segment, candidate: &[Segment]) -> bool {
    matches_common_fields(
        &spec.sound,
        &spec.letter,
        &spec.boundary,
        &spec.class,
        &spec.height,
        &spec.backness,
        &spec.round,
        &spec.length,
        &spec.nasal,
        &spec.place,
        &spec.manner,
        &spec.voice,
        spec.same_as,
        seg,
        candidate,
    )
}

#[allow(clippy::too_many_arguments)]
fn matches_common_fields(
    sound: &[String],
    letter: &[String],
    boundary: &[Boundary],
    class: &[SoundClass],
    height: &[VowelHeight],
    backness: &[VowelBackness],
    round: &[YesNo],
    length: &[SegmentLength],
    nasal: &[YesNo],
    place: &[Place],
    manner: &[Manner],
    voice: &[YesNo],
    same_as: Option<u8>,
    seg: &Segment,
    candidate: &[Segment],
) -> bool {
    if !sound.is_empty()
        && !matches!(&seg.kind, SegmentKind::Sound { id, .. } if sound.iter().any(|s| s == id))
    {
        return false;
    }
    if !letter.is_empty()
        && !matches!(&seg.kind, SegmentKind::Letter { id } if letter.iter().any(|l| l == id))
    {
        return false;
    }
    if !boundary.is_empty()
        && !matches!(seg.kind, SegmentKind::Boundary(b) if boundary.contains(&b))
    {
        return false;
    }
    if !class.is_empty()
        && !matches!(seg.kind, SegmentKind::Sound { class: sc, .. } if class.contains(&sc))
    {
        return false;
    }

    let has_feature_constraints = !height.is_empty()
        || !backness.is_empty()
        || !round.is_empty()
        || !length.is_empty()
        || !nasal.is_empty()
        || !place.is_empty()
        || !manner.is_empty()
        || !voice.is_empty();

    if has_feature_constraints {
        let SegmentKind::Sound { features, .. } = &seg.kind else {
            return false;
        };
        if !opt_in(features.height, height)
            || !opt_in(features.backness, backness)
            || !opt_in(features.round, round)
            || !opt_in(features.length, length)
            || !opt_in(features.nasal, nasal)
            || !opt_in(features.place, place)
            || !opt_in(features.manner, manner)
            || !opt_in(features.voice, voice)
        {
            return false;
        }
    }

    if let Some(target_idx) = same_as {
        let Some(target) = candidate.get(usize::from(target_idx)) else {
            return false;
        };
        if seg.kind != target.kind {
            return false;
        }
    }

    true
}

fn opt_in<T: PartialEq>(actual: Option<T>, allowed: &[T]) -> bool {
    allowed.is_empty() || actual.is_some_and(|v| allowed.contains(&v))
}

fn apply_action(
    rule: &RuleDef,
    matched: &[Segment],
    touched_span: Span,
    lookup: &RuleLookup<'_>,
) -> Result<Vec<Segment>, AlphabetError> {
    match &rule.action {
        RuleAction::Delete => Ok(Vec::new()),
        RuleAction::Set(overrides) => {
            let mut out = Vec::with_capacity(matched.len());
            for seg in matched {
                let mut updated = seg.clone();
                match &mut updated.kind {
                    SegmentKind::Sound { features, .. } => {
                        apply_feature_overrides(features, overrides);
                        out.push(updated);
                    }
                    _ => {
                        return Err(AlphabetError::RulePack {
                            detail: format!(
                                "rule '{}': set action only applies to sound segments",
                                rule.id
                            ),
                        });
                    }
                }
            }
            Ok(out)
        }
        RuleAction::Merge(overrides) => {
            let mut merged = matched[0].clone();
            merged.span = touched_span;
            match &mut merged.kind {
                SegmentKind::Sound { features, .. } => {
                    apply_feature_overrides(features, overrides);
                    Ok(vec![merged])
                }
                _ => Err(AlphabetError::RulePack {
                    detail: format!(
                        "rule '{}': merge action only applies to sound segments",
                        rule.id
                    ),
                }),
            }
        }
        RuleAction::Replace(rep) => {
            expand_replacement(&rule.id, rep, matched, touched_span, lookup)
        }
        RuleAction::InsertBefore(rep) => {
            let mut out = expand_replacement(&rule.id, rep, matched, touched_span, lookup)?;
            out.extend_from_slice(matched);
            Ok(out)
        }
        RuleAction::InsertAfter(rep) => {
            let mut out = matched.to_vec();
            out.extend(expand_replacement(
                &rule.id,
                rep,
                matched,
                touched_span,
                lookup,
            )?);
            Ok(out)
        }
    }
}

fn expand_replacement(
    rule_id: &str,
    rep: &SegmentReplacement,
    matched: &[Segment],
    touched_span: Span,
    lookup: &RuleLookup<'_>,
) -> Result<Vec<Segment>, AlphabetError> {
    match rep {
        SegmentReplacement::Sounds(sound_ids) => {
            let carried = if matched.len() == 1 && sound_ids.len() == 1 {
                match &matched[0].kind {
                    SegmentKind::Sound {
                        id,
                        class,
                        features,
                    } => {
                        let matched_def = lookup.sounds.get(id.as_str()).copied();
                        Some((*class, features, matched_def))
                    }
                    _ => None,
                }
            } else {
                None
            };

            let mut out = Vec::with_capacity(sound_ids.len());
            for id in sound_ids {
                let kind = match id.as_str() {
                    "#" => SegmentKind::Boundary(Boundary::Word),
                    "+" => SegmentKind::Boundary(Boundary::Element),
                    snd_id => {
                        let def =
                            lookup
                                .sounds
                                .get(snd_id)
                                .ok_or_else(|| AlphabetError::RulePack {
                                    detail: format!("rule '{rule_id}': unknown sound '{snd_id}'"),
                                })?;
                        let mut features = FeatureSet {
                            height: def.height,
                            backness: def.backness,
                            round: def.round,
                            length: def.length,
                            nasal: def.nasal,
                            place: def.place,
                            manner: def.manner,
                            voice: def.voice,
                        };
                        if let Some((matched_class, matched_feats, matched_def)) = carried
                            && matched_class == def.class
                        {
                            let default_len = matched_def.and_then(|d| d.length);
                            if matched_feats.length.is_some() && matched_feats.length != default_len
                            {
                                features.length = matched_feats.length;
                            }
                            let default_nasal = matched_def.and_then(|d| d.nasal);
                            if matched_class == SoundClass::Vowel
                                && matched_feats.nasal.is_some()
                                && matched_feats.nasal != default_nasal
                            {
                                features.nasal = matched_feats.nasal;
                            }
                        }
                        SegmentKind::Sound {
                            id: def.id.clone(),
                            class: def.class,
                            features,
                        }
                    }
                };
                out.push(Segment {
                    kind,
                    span: touched_span,
                });
            }
            Ok(out)
        }
        SegmentReplacement::Letters(letter_ids) => Ok(letter_ids
            .iter()
            .map(|id| Segment {
                kind: SegmentKind::Letter { id: id.clone() },
                span: touched_span,
            })
            .collect()),
        SegmentReplacement::Separator(sep) => Ok(vec![Segment {
            kind: SegmentKind::Separator(*sep),
            span: touched_span,
        }]),
        SegmentReplacement::FromLetterTable(true) => {
            let mut out = Vec::with_capacity(matched.len());
            for seg in matched {
                match &seg.kind {
                    SegmentKind::Sound { id, .. } => {
                        if let Some(&letter_id) = lookup.sound_to_letter.get(id.as_str()) {
                            out.push(Segment {
                                kind: SegmentKind::Letter {
                                    id: letter_id.to_owned(),
                                },
                                span: seg.span,
                            });
                        } else {
                            // Preserve unmapped sounds so post-stage validation reports UnmappedSound.
                            out.push(seg.clone());
                        }
                    }
                    _ => out.push(seg.clone()),
                }
            }
            Ok(out)
        }
        SegmentReplacement::FromLetterTable(false) => Ok(matched.to_vec()),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use proptest::prelude::*;
    use unicode_normalization::UnicodeNormalization;

    use crate::Alphabet;
    use crate::error::{AlphabetError, Span};
    use crate::model::{
        Boundary, FeatureSet, FlatSegmentPattern, FlatSegmentPatternSpec, Manner, Place,
        RuleAction, RuleCheck, RuleDef, RuleMode, RuleStage, RuleStatus, SegmentLength,
        SegmentPattern, SegmentPatternSpec, SegmentReplacement, Separator, SoundClass, YesNo,
    };
    use crate::rules::{
        RuleLookup, Segment, SegmentKind, Stage, apply_rules, ensure_all_mapped, format_segments,
    };

    fn test_rule(
        id: &str,
        stage: RuleStage,
        r#match: Vec<SegmentPattern>,
        action: RuleAction,
        mode: RuleMode,
    ) -> RuleDef {
        RuleDef {
            id: id.to_owned(),
            stage,
            note: format!("Note for {id}"),
            warning: None,
            r#match,
            left: Vec::new(),
            right: Vec::new(),
            action,
            mode,
            replaces: None,
            skip_if_word_has: Vec::new(),
            status: RuleStatus::Convention,
            status_note: None,
            check: RuleCheck::Pending,
            sources: vec!["wiktionary-gem-pro".to_owned()],
            examples: Vec::new(),
            since: None,
            read: Vec::new(),
        }
    }

    fn sound_pat(id: &str) -> SegmentPattern {
        SegmentPattern::Spec(Box::new(SegmentPatternSpec {
            sound: vec![id.to_owned()],
            ..Default::default()
        }))
    }

    fn make_sound_seg(alpha: &Alphabet, id: &str, start: usize, end: usize) -> Segment {
        let def = alpha
            .sounds()
            .iter()
            .find(|s| s.id == id)
            .expect("known sound");
        Segment {
            kind: SegmentKind::Sound {
                id: def.id.clone(),
                class: def.class,
                features: FeatureSet {
                    height: def.height,
                    backness: def.backness,
                    round: def.round,
                    length: def.length,
                    nasal: def.nasal,
                    place: def.place,
                    manner: def.manner,
                    voice: def.voice,
                },
            },
            span: Span::new(start, end),
        }
    }

    #[test]
    fn gemination_and_velar_nasal_execute_with_exact_spans_and_trace() {
        let alpha = Alphabet::builtin();
        let lookup = RuleLookup::phonology_only(alpha.sounds());

        // 1. gem.gemination on *mannaz: n (3..4) + n (4..5) -> n:long (3..5)
        let mannaz = alpha
            .run_phonology("gem-pro.wiktionary", "*mannaz", true)
            .unwrap();
        assert_eq!(mannaz.normalised_text, "mannaz");
        assert_eq!(
            mannaz
                .segments
                .iter()
                .map(|s| match &s.kind {
                    SegmentKind::Sound { id, features, .. } =>
                        (id.as_str(), features.length, s.span),
                    _ => panic!("expected sound"),
                })
                .collect::<Vec<_>>(),
            vec![
                ("m", Some(SegmentLength::Short), Span::new(1, 2)),
                ("a", Some(SegmentLength::Short), Span::new(2, 3)),
                ("n", Some(SegmentLength::Long), Span::new(3, 5)),
                ("a", Some(SegmentLength::Short), Span::new(5, 6)),
                ("z", Some(SegmentLength::Short), Span::new(6, 7)),
            ]
        );
        assert_eq!(mannaz.trace.len(), 3);
        assert_eq!(mannaz.trace[0].stage, Stage::Normalise);
        assert_eq!(mannaz.trace[1].stage, Stage::Segment);
        assert_eq!(mannaz.trace[1].after, "m a n n a z");
        assert_eq!(mannaz.trace[2].stage, Stage::Phonology);
        assert_eq!(mannaz.trace[2].rule, "gem.gemination");
        assert_eq!(mannaz.trace[2].before, "n n");
        assert_eq!(mannaz.trace[2].after, "n:long");
        assert_eq!(mannaz.trace[2].span, Span::new(3, 5));

        // 2. gem.velar-nasal on *ingwaz -> i ŋ gʷ a z
        let ingwaz = alpha
            .run_phonology("gem-pro.wiktionary", "*ingwaz", true)
            .unwrap();
        assert_eq!(format_segments(&ingwaz.segments, &lookup), "i ŋ gʷ a z");
        assert_eq!(ingwaz.segments[1].span, Span::new(2, 3));
        assert_eq!(ingwaz.trace[1].stage, Stage::Segment);
        assert_eq!(ingwaz.trace[1].after, "i n gʷ a z");
        assert_eq!(ingwaz.trace[2].rule, "gem.velar-nasal");
        assert_eq!(ingwaz.trace[2].before, "n");
        assert_eq!(ingwaz.trace[2].after, "ŋ");
        assert_eq!(ingwaz.trace[2].span, Span::new(2, 3));

        // 3. gem.velar-nasal on *bankiz -> b a ŋ k i z
        let bankiz = alpha
            .run_phonology("gem-pro.wiktionary", "*bankiz", true)
            .unwrap();
        assert_eq!(format_segments(&bankiz.segments, &lookup), "b a ŋ k i z");
        assert_eq!(bankiz.segments[2].span, Span::new(3, 4));
        assert_eq!(bankiz.trace[2].rule, "gem.velar-nasal");
        assert_eq!(bankiz.trace[2].span, Span::new(3, 4));

        // 4. Geminate n before velar (*brannkaz) keeps length = Long after velar assimilation.
        let brannkaz = alpha
            .run_phonology("gem-pro.wiktionary", "*brannkaz", true)
            .unwrap();
        assert_eq!(
            format_segments(&brannkaz.segments, &lookup),
            "b r a ŋ:long k a z"
        );
        assert_eq!(brannkaz.segments[3].span, Span::new(4, 6));
        assert_eq!(brannkaz.trace[2].rule, "gem.gemination");
        assert_eq!(brannkaz.trace[2].after, "n:long");
        assert_eq!(brannkaz.trace[3].rule, "gem.velar-nasal");
        assert_eq!(brannkaz.trace[3].before, "n:long");
        assert_eq!(brannkaz.trace[3].after, "ŋ:long");

        // 5. NFD + uppercase preservation through phonology rules:
        // "*" (0..1) + "K" (1..2) + "A" (2..3) + "T" (3..4) + "T" (4..5) + "U\u{0304}" (5..8) + "Z" (8..9)
        let nfd_gem = alpha
            .run_phonology("gem-pro.wiktionary", "*KATTU\u{0304}Z", true)
            .unwrap();
        assert_eq!(
            format_segments(&nfd_gem.segments, &lookup),
            "k a t:long u:long z"
        );
        assert_eq!(nfd_gem.segments[2].span, Span::new(3, 5));
        assert_eq!(nfd_gem.segments[3].span, Span::new(5, 8));
        assert_eq!(nfd_gem.segments[4].span, Span::new(8, 9));
    }

    #[test]
    fn all_phonology_rule_examples_execute_to_expected_output() {
        let alpha = Alphabet::builtin();
        let lookup = RuleLookup::phonology_only(alpha.sounds());
        let mut checked = 0usize;

        for profile in alpha.phonology_profiles() {
            for rule in &profile.rule {
                assert!(
                    !rule.examples.is_empty(),
                    "rule '{}' in '{}' must define at least one example",
                    rule.id,
                    profile.id
                );
                for example in &rule.examples {
                    let (lhs, rhs) = example.split_once("->").unwrap_or_else(|| {
                        panic!(
                            "malformed example '{example}' in rule '{}': expected 'input -> output'",
                            rule.id
                        )
                    });
                    let input = lhs.trim();
                    let expected = rhs.trim();
                    let res = alpha.run_phonology(&profile.id, input, false).unwrap();
                    let actual = format_segments(&res.segments, &lookup);
                    assert_eq!(
                        actual, expected,
                        "example '{example}' in rule '{}' failed",
                        rule.id
                    );
                    checked += 1;
                }
            }
        }
        assert!(
            checked >= 4,
            "expected at least 4 rule examples, got {checked}"
        );
    }

    #[test]
    fn simultaneous_non_overlapping_matching_and_file_order_semantics() {
        let alpha = Alphabet::builtin();
        let lookup = RuleLookup::phonology_only(alpha.sounds());

        let mut r1 = test_rule(
            "test.left-a-to-i",
            RuleStage::Phonology,
            vec![sound_pat("a")],
            RuleAction::Replace(SegmentReplacement::Sounds(vec!["i".to_owned()])),
            RuleMode::Always,
        );
        r1.left = vec![sound_pat("a")];

        let mut r2 = test_rule(
            "test.i-before-i-to-u",
            RuleStage::Phonology,
            vec![sound_pat("i")],
            RuleAction::Replace(SegmentReplacement::Sounds(vec!["u".to_owned()])),
            RuleMode::Always,
        );
        r2.right = vec![sound_pat("i")];

        let input = vec![
            make_sound_seg(alpha, "a", 0, 1),
            make_sound_seg(alpha, "a", 1, 2),
            make_sound_seg(alpha, "a", 2, 3),
        ];

        let (out, trace) = apply_rules(&[r1, r2], input, &lookup, &BTreeSet::new(), true).unwrap();
        assert_eq!(format_segments(&out, &lookup), "a u i");
        assert_eq!(out[0].span, Span::new(0, 1));
        assert_eq!(out[1].span, Span::new(1, 2));
        assert_eq!(out[2].span, Span::new(2, 3));
        assert_eq!(trace.len(), 3);
        assert_eq!(trace[0].rule, "test.left-a-to-i");
        assert_eq!(trace[0].span, Span::new(1, 2));
        assert_eq!(trace[1].rule, "test.left-a-to-i");
        assert_eq!(trace[1].span, Span::new(2, 3));
        assert_eq!(trace[2].rule, "test.i-before-i-to-u");
        assert_eq!(trace[2].span, Span::new(1, 2));

        // Non-overlapping 2-segment match on 3 identical consonants merges first two, leaves third.
        let non_overlap = alpha
            .run_phonology("gem-pro.wiktionary", "annna", true)
            .unwrap();
        assert_eq!(
            format_segments(&non_overlap.segments, &lookup),
            "a n:long n a"
        );
        assert_eq!(non_overlap.segments[1].span, Span::new(1, 3));
        assert_eq!(non_overlap.segments[2].span, Span::new(3, 4));
    }

    #[test]
    fn covers_every_action_any_of_boundary_modes_and_toggles() {
        let alpha = Alphabet::builtin();
        let script = &alpha.payload().scripts[0];
        let lookup = RuleLookup::with_script(alpha.sounds(), script);

        // 1. Set action changing length, nasal, and voice (verify before != after)
        let rule_set_vowel = test_rule(
            "test.set-vowel",
            RuleStage::Feature,
            vec![SegmentPattern::Spec(Box::new(SegmentPatternSpec {
                class: vec![SoundClass::Vowel],
                any_of: vec![FlatSegmentPattern::Spec(Box::new(FlatSegmentPatternSpec {
                    length: vec![SegmentLength::Long],
                    nasal: vec![YesNo::Yes],
                    ..Default::default()
                }))],
                ..Default::default()
            }))],
            RuleAction::Set(FeatureSet {
                length: Some(SegmentLength::Short),
                nasal: Some(YesNo::No),
                ..Default::default()
            }),
            RuleMode::Always,
        );
        let rule_set_cons = test_rule(
            "test.set-cons-voice-place",
            RuleStage::Feature,
            vec![sound_pat("p")],
            RuleAction::Set(FeatureSet {
                place: Some(Place::Dental),
                manner: Some(Manner::Fricative),
                voice: Some(YesNo::Yes),
                ..Default::default()
            }),
            RuleMode::Always,
        );

        // 2. Delete action (with boundary left context `#`)
        let mut rule_del = test_rule(
            "test.delete-default",
            RuleStage::Cluster,
            vec![sound_pat("z")],
            RuleAction::Delete,
            RuleMode::Default,
        );
        rule_del.left = vec![SegmentPattern::Boundary(Boundary::Word)];

        // 3. InsertAfter action (variant mode)
        let rule_ins_after = test_rule(
            "test.insert-after-variant",
            RuleStage::Cluster,
            vec![sound_pat("a")],
            RuleAction::InsertAfter(SegmentReplacement::Sounds(vec!["+".to_owned()])),
            RuleMode::Variant,
        );

        // 4. InsertBefore action on a 2-segment match (inherits union span of both matched segments)
        let rule_ins_before = test_rule(
            "test.insert-before-multi",
            RuleStage::Cluster,
            vec![sound_pat("p"), sound_pat("k")],
            RuleAction::InsertBefore(SegmentReplacement::Separator(Separator::SingleDot)),
            RuleMode::Variant,
        );

        // 5. Replace via FromLetterTable
        let rule_letters = test_rule(
            "test.letter-table",
            RuleStage::Letter,
            vec![SegmentPattern::Spec(Box::new(SegmentPatternSpec {
                class: vec![SoundClass::Vowel, SoundClass::Consonant],
                ..Default::default()
            }))],
            RuleAction::Replace(SegmentReplacement::FromLetterTable(true)),
            RuleMode::Always,
        );

        let rules = vec![
            rule_set_vowel,
            rule_set_cons,
            rule_del,
            rule_ins_after,
            rule_ins_before,
            rule_letters,
        ];

        let segs = vec![
            Segment {
                kind: SegmentKind::Boundary(Boundary::Word),
                span: Span::new(0, 1),
            },
            make_sound_seg(alpha, "z", 1, 2),
            make_sound_seg(alpha, "p", 2, 4),
            make_sound_seg(alpha, "k", 4, 7),
            Segment {
                kind: SegmentKind::Sound {
                    id: "a".to_owned(),
                    class: SoundClass::Vowel,
                    features: FeatureSet {
                        height: Some(crate::VowelHeight::Low),
                        backness: Some(crate::VowelBackness::Front),
                        round: Some(YesNo::No),
                        length: Some(SegmentLength::Long),
                        nasal: Some(YesNo::Yes),
                        ..Default::default()
                    },
                },
                span: Span::new(7, 9),
            },
        ];

        let (main_out, main_trace) =
            apply_rules(&rules, segs.clone(), &lookup, &BTreeSet::new(), true).unwrap();
        assert_eq!(
            format_segments(&main_out, &lookup),
            "# elder.pertho elder.kaunan elder.ansuz"
        );
        ensure_all_mapped("test.ortho", &main_out).unwrap();
        assert_eq!(main_trace[0].rule, "test.set-vowel");
        assert_eq!(main_trace[0].before, "a:long:nasal");
        assert_eq!(main_trace[0].after, "a");
        assert_eq!(main_trace[1].rule, "test.set-cons-voice-place");
        assert_eq!(main_trace[1].before, "p");
        assert_eq!(
            main_trace[1].after,
            "p:place=dental:manner=fricative:voice=yes"
        );
        assert_ne!(main_trace[1].before, main_trace[1].after);
        assert_eq!(main_trace[2].rule, "test.delete-default");
        assert_eq!(main_trace[2].after, "");
        assert_eq!(main_trace[2].span, Span::new(1, 2));

        // Toggled run checks multi-segment union span on InsertBefore (p 2..4 + k 4..7 -> 2..7).
        let toggled: BTreeSet<&str> = [
            "test.delete-default",
            "test.insert-after-variant",
            "test.insert-before-multi",
        ]
        .into_iter()
        .collect();
        let (alt_out, alt_trace) = apply_rules(&rules, segs, &lookup, &toggled, true).unwrap();
        assert_eq!(
            format_segments(&alt_out, &lookup),
            "# elder.algiz ᛫ elder.pertho elder.kaunan elder.ansuz +"
        );
        assert_eq!(
            alt_out[2].kind,
            SegmentKind::Separator(Separator::SingleDot)
        );
        assert_eq!(alt_out[2].span, Span::new(2, 7));
        let ins_before_step = alt_trace
            .iter()
            .find(|s| s.rule == "test.insert-before-multi")
            .unwrap();
        assert_eq!(ins_before_step.span, Span::new(2, 7));

        let unmapped = vec![make_sound_seg(alpha, "a", 4, 6)];
        assert_eq!(
            ensure_all_mapped("elder-futhark.early", &unmapped).unwrap_err(),
            AlphabetError::UnmappedSound {
                sound: "a".to_owned(),
                span: Span::new(4, 6),
                profile: "elder-futhark.early".to_owned(),
            }
        );
    }

    #[test]
    fn multi_segment_replace_inherits_union_span() {
        let alpha = Alphabet::builtin();
        let lookup = RuleLookup::phonology_only(alpha.sounds());
        let rep_rule = test_rule(
            "test.replace-two",
            RuleStage::Phonology,
            vec![sound_pat("k"), sound_pat("w")],
            RuleAction::Replace(SegmentReplacement::Sounds(vec!["kʷ".to_owned()])),
            RuleMode::Always,
        );
        let segs = vec![
            make_sound_seg(alpha, "a", 0, 1),
            make_sound_seg(alpha, "k", 1, 3),
            make_sound_seg(alpha, "w", 3, 6),
        ];
        let (out, trace) = apply_rules(&[rep_rule], segs, &lookup, &BTreeSet::new(), true).unwrap();
        assert_eq!(format_segments(&out, &lookup), "a kʷ");
        assert_eq!(out[1].span, Span::new(1, 6));
        assert_eq!(trace[0].span, Span::new(1, 6));
    }

    #[test]
    fn single_sound_replace_feature_carry_guards_class_and_default() {
        let alpha = Alphabet::builtin();
        let lookup = RuleLookup::phonology_only(alpha.sounds());

        // 1. Cross-class replace (long vowel -> consonant) must NOT copy Long onto consonant.
        let v_to_c = test_rule(
            "test.v-to-c",
            RuleStage::Phonology,
            vec![sound_pat("i")],
            RuleAction::Replace(SegmentReplacement::Sounds(vec!["j".to_owned()])),
            RuleMode::Always,
        );
        let long_i = vec![Segment {
            kind: SegmentKind::Sound {
                id: "i".to_owned(),
                class: SoundClass::Vowel,
                features: FeatureSet {
                    height: Some(crate::VowelHeight::High),
                    backness: Some(crate::VowelBackness::Front),
                    round: Some(YesNo::No),
                    length: Some(SegmentLength::Long),
                    nasal: Some(YesNo::No),
                    ..Default::default()
                },
            },
            span: Span::new(0, 2),
        }];
        let (out_c, _) = apply_rules(&[v_to_c], long_i, &lookup, &BTreeSet::new(), false).unwrap();
        assert_eq!(format_segments(&out_c, &lookup), "j");
        assert!(matches!(
            &out_c[0].kind,
            SegmentKind::Sound { features, .. } if features.length == Some(SegmentLength::Short)
        ));

        // 2. Short sound matching its inventory default replaced by a sound whose inventory
        //    default is Long keeps the replacement sound's Long default.
        let mut custom_sounds = alpha.sounds().to_vec();
        let o_def = custom_sounds.iter_mut().find(|s| s.id == "o").unwrap();
        o_def.length = Some(SegmentLength::Long);
        let custom_lookup = RuleLookup::phonology_only(&custom_sounds);

        let a_to_o = test_rule(
            "test.a-to-long-default-o",
            RuleStage::Phonology,
            vec![sound_pat("a")],
            RuleAction::Replace(SegmentReplacement::Sounds(vec!["o".to_owned()])),
            RuleMode::Always,
        );
        let short_a = vec![make_sound_seg(alpha, "a", 0, 1)];
        let (out_o, _) =
            apply_rules(&[a_to_o], short_a, &custom_lookup, &BTreeSet::new(), false).unwrap();
        assert!(matches!(
            &out_o[0].kind,
            SegmentKind::Sound { id, features, .. }
                if id == "o" && features.length == Some(SegmentLength::Long)
        ));
    }

    proptest! {
        #[test]
        fn phonology_engine_preserves_spans_coverage_determinism_and_fixpoint(
            units in prop::collection::vec(
                prop_oneof![
                    Just("a"), Just("ā"), Just("ą"),
                    Just("e"), Just("ē"), Just("ē₂"), Just("ê"),
                    Just("i"), Just("ī"), Just("į"), Just("į̄"),
                    Just("ō"), Just("ô"), Just("ǭ"), Just("ǫ̂"),
                    Just("u"), Just("ū"), Just("ų"),
                    Just("þ"), Just("th"), Just("ƕ"), Just("hw"), Just("kw"), Just("gw"),
                    Just("h"), Just("f"), Just("p"), Just("t"), Just("k"),
                    Just("b"), Just("d"), Just("g"), Just("s"), Just("z"),
                    Just("m"), Just("n"), Just("l"), Just("r"), Just("j"), Just("w"),
                ],
                1..20
            ),
            with_asterisk in any::<bool>(),
            uppercase in any::<bool>(),
            use_nfd in any::<bool>(),
        ) {
            let alpha = Alphabet::builtin();
            let mut caller = units.concat();
            if uppercase {
                caller = caller.to_uppercase();
            }
            if use_nfd {
                caller = caller.nfd().collect();
            }
            if with_asterisk {
                caller.insert(0, '*');
            }

            let run1 = alpha.run_phonology("gem-pro.wiktionary", &caller, true).unwrap();
            let run2 = alpha.run_phonology("gem-pro.wiktionary", &caller, true).unwrap();
            prop_assert_eq!(&run1, &run2);

            // 1. Output spans are non-decreasing and within caller byte bounds.
            let mut prev_start = 0usize;
            for seg in &run1.segments {
                prop_assert!(seg.span.start < seg.span.end);
                prop_assert!(seg.span.end <= caller.len());
                prop_assert!(seg.span.start >= prev_start);
                prev_start = seg.span.start;
            }

            // 2. Trace spans sit inside caller bounds.
            for step in &run1.trace {
                prop_assert!(step.span.start <= step.span.end);
                prop_assert!(step.span.end <= caller.len());
            }

            // 3. Output spans plus stripped/deleted trace spans cover every caller byte.
            let mut covered = vec![false; caller.len()];
            for seg in &run1.segments {
                for b in &mut covered[seg.span.start..seg.span.end] {
                    *b = true;
                }
            }
            for step in &run1.trace {
                if step.after.is_empty() {
                    for b in &mut covered[step.span.start..step.span.end] {
                        *b = true;
                    }
                }
            }
            prop_assert!(
                covered.iter().all(|&b| b),
                "uncovered bytes in {:?}: {:?}",
                caller,
                covered
            );

            // 4. Rerunning phonology rules on output segments is a fixpoint (no further rewrites).
            let phon_profile = &alpha.phonology_profiles()[0];
            let lookup = RuleLookup::phonology_only(alpha.sounds());
            let (rerun_segs, rerun_trace) = apply_rules(
                &phon_profile.rule,
                run1.segments.clone(),
                &lookup,
                &BTreeSet::new(),
                true,
            )
            .unwrap();
            prop_assert_eq!(rerun_segs, run1.segments);
            prop_assert!(rerun_trace.is_empty());
        }
    }
}
