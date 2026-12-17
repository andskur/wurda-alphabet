//! Deterministic segment-level rule engine for phonology and orthography stages.

use std::collections::{BTreeMap, BTreeSet};

use crate::error::{AlphabetError, Span};
use crate::model::{
    Boundary, FeatureSet, FlatSegmentPattern, FlatSegmentPatternSpec, RuleAction, RuleDef,
    RuleMode, RuleStage, ScriptFile, SegmentPattern, SegmentReplacement, Separator, SoundClass,
    SoundDef,
};

/// Processing stage recorded in a rule trace entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Stage {
    /// Input normalisation and substitution stage.
    Normalise,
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
pub(crate) struct TraceStep {
    pub stage: Stage,
    pub rule: String,
    pub note: String,
    pub before: String,
    pub after: String,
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
    #[allow(dead_code)]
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
pub(crate) fn format_segments(segments: &[Segment]) -> String {
    segments
        .iter()
        .map(format_single_segment)
        .collect::<Vec<_>>()
        .join(" ")
}

fn format_single_segment(seg: &Segment) -> String {
    match &seg.kind {
        SegmentKind::Sound {
            id,
            class,
            features,
        } => {
            let mut out = id.clone();
            match features.length {
                Some(crate::model::SegmentLength::Long) => out.push_str(":long"),
                Some(crate::model::SegmentLength::Overlong) => out.push_str(":overlong"),
                Some(crate::model::SegmentLength::Short) | None => {}
            }
            if *class == SoundClass::Vowel && features.nasal == Some(crate::model::YesNo::Yes) {
                out.push_str(":nasal");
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

/// Returns whether `rule` is active under `toggled_ids`.
pub(crate) fn is_rule_active(rule: &RuleDef, toggled_ids: &BTreeSet<&str>) -> bool {
    match rule.mode {
        RuleMode::Always => true,
        RuleMode::Default => !toggled_ids.contains(rule.id.as_str()),
        RuleMode::Variant => toggled_ids.contains(rule.id.as_str()),
    }
}

/// Generates single-rule and two-rule toggle combinations in rule order per the spec.
#[allow(dead_code)]
pub(crate) fn alternative_toggle_sets(rules: &[RuleDef]) -> Vec<Vec<String>> {
    let toggleable: Vec<&str> = rules
        .iter()
        .filter(|r| matches!(r.mode, RuleMode::Default | RuleMode::Variant))
        .map(|r| r.id.as_str())
        .collect();

    let mut sets = Vec::new();
    for &id in &toggleable {
        sets.push(vec![id.to_owned()]);
    }
    for i in 0..toggleable.len() {
        for j in (i + 1)..toggleable.len() {
            sets.push(vec![toggleable[i].to_owned(), toggleable[j].to_owned()]);
        }
    }
    sets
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
            if rule_matches_at(&segments, pos, rule) {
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
                    before: format_segments(matched),
                    after: format_segments(&emitted),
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
#[allow(dead_code)]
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

fn rule_matches_at(segments: &[Segment], pos: usize, rule: &RuleDef) -> bool {
    let match_len = rule.r#match.len();
    let left_len = rule.left.len();
    let right_len = rule.right.len();

    if pos < left_len || pos + match_len + right_len > segments.len() {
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

    let left_slice = &segments[pos - left_len..pos];
    let left_ok = rule
        .left
        .iter()
        .zip(left_slice.iter())
        .all(|(pat, seg)| matches_pattern(pat, seg, candidate));
    if !left_ok {
        return false;
    }

    let right_slice = &segments[pos + match_len..pos + match_len + right_len];
    rule.right
        .iter()
        .zip(right_slice.iter())
        .all(|(pat, seg)| matches_pattern(pat, seg, candidate))
}

fn matches_pattern(pat: &SegmentPattern, seg: &Segment, candidate: &[Segment]) -> bool {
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
    class: &[crate::model::SoundClass],
    height: &[crate::model::VowelHeight],
    backness: &[crate::model::VowelBackness],
    round: &[crate::model::YesNo],
    length: &[crate::model::SegmentLength],
    nasal: &[crate::model::YesNo],
    place: &[crate::model::Place],
    manner: &[crate::model::Manner],
    voice: &[crate::model::YesNo],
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
            let mut out = Vec::with_capacity(sound_ids.len());
            for id in sound_ids {
                let kind =
                    match id.as_str() {
                        "#" => SegmentKind::Boundary(Boundary::Word),
                        "+" => SegmentKind::Boundary(Boundary::Element),
                        snd_id => {
                            let def = lookup.sounds.get(snd_id).ok_or_else(|| {
                                AlphabetError::RulePack {
                                    detail: format!("rule '{rule_id}': unknown sound '{snd_id}'"),
                                }
                            })?;
                            SegmentKind::Sound {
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

    use crate::Alphabet;
    use crate::error::{AlphabetError, Span};
    use crate::model::{
        Boundary, FeatureSet, FlatSegmentPattern, FlatSegmentPatternSpec, RuleAction, RuleCheck,
        RuleDef, RuleMode, RuleStage, RuleStatus, SegmentLength, SegmentPattern,
        SegmentPatternSpec, SegmentReplacement, Separator, SoundClass, YesNo,
    };
    use crate::rules::{
        RuleLookup, Segment, SegmentKind, Stage, alternative_toggle_sets, apply_rules,
        ensure_all_mapped, format_segments,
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
            r#match,
            left: Vec::new(),
            right: Vec::new(),
            action,
            mode,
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
        assert_eq!(mannaz.trace.len(), 2);
        assert_eq!(mannaz.trace[0].stage, Stage::Normalise);
        assert_eq!(mannaz.trace[1].stage, Stage::Phonology);
        assert_eq!(mannaz.trace[1].rule, "gem.gemination");
        assert_eq!(mannaz.trace[1].before, "n n");
        assert_eq!(mannaz.trace[1].after, "n:long");
        assert_eq!(mannaz.trace[1].span, Span::new(3, 5));

        // 2. gem.velar-nasal on *ingwaz -> i ŋ gʷ a z
        let ingwaz = alpha
            .run_phonology("gem-pro.wiktionary", "*ingwaz", true)
            .unwrap();
        assert_eq!(format_segments(&ingwaz.segments), "i ŋ gʷ a z");
        assert_eq!(ingwaz.segments[1].span, Span::new(2, 3));
        assert_eq!(ingwaz.trace[1].rule, "gem.velar-nasal");
        assert_eq!(ingwaz.trace[1].before, "n");
        assert_eq!(ingwaz.trace[1].after, "ŋ");
        assert_eq!(ingwaz.trace[1].span, Span::new(2, 3));

        // 3. gem.velar-nasal on *bankiz -> b a ŋ k i z
        let bankiz = alpha
            .run_phonology("gem-pro.wiktionary", "*bankiz", true)
            .unwrap();
        assert_eq!(format_segments(&bankiz.segments), "b a ŋ k i z");
        assert_eq!(bankiz.segments[2].span, Span::new(3, 4));
        assert_eq!(bankiz.trace[1].rule, "gem.velar-nasal");
        assert_eq!(bankiz.trace[1].span, Span::new(3, 4));

        // 4. NFD + uppercase preservation through phonology rules:
        // "*" (0..1) + "K" (1..2) + "A" (2..3) + "T" (3..4) + "T" (4..5) + "U\u{0304}" (5..8) + "Z" (8..9)
        let nfd_gem = alpha
            .run_phonology("gem-pro.wiktionary", "*KATTU\u{0304}Z", true)
            .unwrap();
        assert_eq!(format_segments(&nfd_gem.segments), "k a t:long u:long z");
        assert_eq!(nfd_gem.segments[2].span, Span::new(3, 5));
        assert_eq!(nfd_gem.segments[3].span, Span::new(5, 8));
        assert_eq!(nfd_gem.segments[4].span, Span::new(8, 9));
    }

    #[test]
    fn simultaneous_non_overlapping_matching_and_file_order_semantics() {
        let alpha = Alphabet::builtin();
        let lookup = RuleLookup::phonology_only(alpha.sounds());

        // Rule with left = [{ sound = "a" }] turning "a" -> "i" on "a a a".
        // Because all matches are found on the sequence as it stood BEFORE the rule
        // and applied together, indices 1 and 2 BOTH match (producing "a i i"),
        // whereas sequential mutation would skip index 2!
        let mut r1 = test_rule(
            "test.left-a-to-i",
            RuleStage::Phonology,
            vec![sound_pat("a")],
            RuleAction::Replace(SegmentReplacement::Sounds(vec!["i".to_owned()])),
            RuleMode::Always,
        );
        r1.left = vec![sound_pat("a")];

        // File-ordered second rule turns "i" -> "u" only when followed by "i"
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
        assert_eq!(format_segments(&out), "a u i");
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
        assert_eq!(format_segments(&non_overlap.segments), "a n:long n a");
        assert_eq!(non_overlap.segments[1].span, Span::new(1, 3));
        assert_eq!(non_overlap.segments[2].span, Span::new(3, 4));
    }

    #[test]
    fn covers_every_action_any_of_boundary_modes_and_toggles() {
        let alpha = Alphabet::builtin();
        let script = &alpha.payload().scripts[0];
        let lookup = RuleLookup::with_script(alpha.sounds(), script);

        // 1. Set action (long nasal vowel -> short oral vowel)
        let rule_set = test_rule(
            "test.set",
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

        // 4. InsertBefore action (variant mode)
        let rule_ins_before = test_rule(
            "test.insert-before-variant",
            RuleStage::Cluster,
            vec![sound_pat("k")],
            RuleAction::InsertBefore(SegmentReplacement::Separator(Separator::SingleDot)),
            RuleMode::Variant,
        );

        // 5. Replace with Letters & FromLetterTable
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
            rule_set,
            rule_del,
            rule_ins_after,
            rule_ins_before,
            rule_letters,
        ];

        // Check toggle generator order: singles then pairs in rule order.
        assert_eq!(
            alternative_toggle_sets(&rules),
            vec![
                vec!["test.delete-default".to_owned()],
                vec!["test.insert-after-variant".to_owned()],
                vec!["test.insert-before-variant".to_owned()],
                vec![
                    "test.delete-default".to_owned(),
                    "test.insert-after-variant".to_owned()
                ],
                vec![
                    "test.delete-default".to_owned(),
                    "test.insert-before-variant".to_owned()
                ],
                vec![
                    "test.insert-after-variant".to_owned(),
                    "test.insert-before-variant".to_owned()
                ],
            ]
        );

        let segs = vec![
            Segment {
                kind: SegmentKind::Boundary(Boundary::Word),
                span: Span::new(0, 1),
            },
            make_sound_seg(alpha, "z", 1, 2),
            make_sound_seg(alpha, "k", 2, 3),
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
                span: Span::new(3, 4),
            },
        ];

        // Default run: deletes 'z' after '#', sets 'a' short oral, maps k & a to letters.
        let (main_out, main_trace) =
            apply_rules(&rules, segs.clone(), &lookup, &BTreeSet::new(), true).unwrap();
        assert_eq!(format_segments(&main_out), "# elder.kaunan elder.ansuz");
        ensure_all_mapped("test.ortho", &main_out).unwrap();
        assert_eq!(main_trace[0].rule, "test.set");
        assert_eq!(main_trace[1].rule, "test.delete-default");
        assert_eq!(main_trace[1].after, "");
        assert_eq!(main_trace[1].span, Span::new(1, 2));

        // Toggled run: skips default delete, activates both variants.
        let toggled: BTreeSet<&str> = [
            "test.delete-default",
            "test.insert-after-variant",
            "test.insert-before-variant",
        ]
        .into_iter()
        .collect();
        let (alt_out, _) = apply_rules(&rules, segs, &lookup, &toggled, false).unwrap();
        assert_eq!(
            format_segments(&alt_out),
            "# elder.algiz ᛫ elder.kaunan elder.ansuz +"
        );

        // ensure_all_mapped fails with UnmappedSound naming profile, sound, and span.
        let unmapped = vec![make_sound_seg(alpha, "a", 4, 6)];
        assert_eq!(
            ensure_all_mapped("elder-futhark.early", &unmapped).unwrap_err(),
            AlphabetError::UnmappedSound {
                sound: "a".to_owned(),
                span: Span::new(4, 6),
                profile: "elder-futhark.early".to_owned(),
            }
        );

        // Determinism across repeated runs.
        let a = alpha
            .run_phonology("gem-pro.wiktionary", "*mannaz *ingwaz *bankiz", true)
            .unwrap();
        let b = alpha
            .run_phonology("gem-pro.wiktionary", "*mannaz *ingwaz *bankiz", true)
            .unwrap();
        assert_eq!(a, b);
    }
}
