//! Proto-Germanic (and general phonology) input normalisation and segmentation.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use unicode_normalization::{UnicodeNormalization, char::canonical_combining_class, is_nfc};

use crate::error::{AlphabetError, Span};
use crate::model::{
    Boundary, FeatureSet, PhonologyProfile, SoundClass, SoundDef, SubstitutionRule,
};

/// Maximum number of characters allowed in input text to write (per spec Limits).
pub(crate) const MAX_WRITE_CHARS: usize = 256;

/// Maximum number of space-separated words allowed in input text to write (per spec Limits).
pub(crate) const MAX_WRITE_WORDS: usize = 32;

/// Canonical sound or boundary segment emitted by phonology segmentation.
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
}

/// Segmented unit carrying its exact byte span in the caller's original input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Segment {
    pub kind: SegmentKind,
    pub span: Span,
}

/// Trace record for a normalisation transformation (asterisk strip or substitution).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NormaliseStep {
    pub rule: String,
    pub note: String,
    pub before: String,
    pub after: String,
    pub span: Span,
    pub proposed: bool,
    pub is_substitution: bool,
}

/// Result of normalising and segmenting a phonology profile's input text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SegmentedInput {
    pub normalised_text: String,
    pub segments: Vec<Segment>,
    pub trace: Vec<NormaliseStep>,
    pub had_substitution: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TrackedChar {
    ch: char,
    span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CompiledSubstitution {
    from: String,
    to: String,
    from_chars: Vec<char>,
    to_chars: Vec<char>,
    only_if_absent_chars: Option<Vec<char>>,
    between_elements: bool,
    proposed: bool,
    note: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CompiledSegment {
    notation: String,
    notation_chars: Vec<char>,
    kind: SegmentKind,
}

/// Precomputed normalisation and longest-match segmentation tables for one phonology profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PhonologyNormaliser {
    lowercase: bool,
    strip_leading_asterisk: bool,
    substitutions: Vec<CompiledSubstitution>,
    segments: Vec<CompiledSegment>,
}

impl PhonologyNormaliser {
    /// Builds normalisation and segmentation tables from validated sound and phonology data.
    pub(crate) fn from_profile(
        sounds: &[SoundDef],
        profile: &PhonologyProfile,
    ) -> Result<Self, AlphabetError> {
        let sound_map: BTreeMap<&str, &SoundDef> =
            sounds.iter().map(|s| (s.id.as_str(), s)).collect();

        let substitutions = profile
            .normalise
            .substitutions
            .iter()
            .map(compile_substitution)
            .collect();

        let mut segments = Vec::with_capacity(profile.segment.len());
        for mapping in &profile.segment {
            let kind = match mapping.sound.as_str() {
                "#" => SegmentKind::Boundary(Boundary::Word),
                "+" => SegmentKind::Boundary(Boundary::Element),
                sound_id => {
                    let def = sound_map
                        .get(sound_id)
                        .ok_or_else(|| AlphabetError::RulePack {
                            detail: format!(
                                "phonology '{}': unknown sound '{}'",
                                profile.id, sound_id
                            ),
                        })?;
                    SegmentKind::Sound {
                        id: def.id.clone(),
                        class: def.class,
                        features: merge_sound_features(def, mapping.features.as_ref()),
                    }
                }
            };
            segments.push(CompiledSegment {
                notation_chars: mapping.notation.chars().collect(),
                notation: mapping.notation.clone(),
                kind,
            });
        }

        // Longest match first by character length, then UTF-8 byte length, then code point order.
        segments.sort_by(|a, b| {
            Reverse(a.notation_chars.len())
                .cmp(&Reverse(b.notation_chars.len()))
                .then_with(|| Reverse(a.notation.len()).cmp(&Reverse(b.notation.len())))
                .then_with(|| a.notation.cmp(&b.notation))
        });

        Ok(Self {
            lowercase: profile.normalise.lowercase,
            strip_leading_asterisk: profile.normalise.strip_leading_asterisk,
            substitutions,
            segments,
        })
    }

    /// Normalises caller text and segments it into sound/boundary units with caller byte spans.
    pub(crate) fn normalise_and_segment(
        &self,
        input: &str,
    ) -> Result<SegmentedInput, AlphabetError> {
        if input.chars().take(MAX_WRITE_CHARS + 1).count() > MAX_WRITE_CHARS {
            return Err(AlphabetError::InputTooLong {
                field: "text".to_owned(),
                limit: MAX_WRITE_CHARS,
            });
        }

        let mut chars = normalise_nfc_case_with_spans(input, self.lowercase);
        collapse_ascii_spaces(&mut chars);
        if chars.is_empty() {
            return Err(AlphabetError::EmptyInput);
        }

        let mut trace = Vec::new();
        if self.strip_leading_asterisk {
            chars = strip_word_leading_asterisks(&chars, &mut trace);
            collapse_ascii_spaces(&mut chars);
            if chars.is_empty() {
                return Err(AlphabetError::EmptyInput);
            }
        }

        let word_count = chars
            .split(|tc| tc.ch == ' ')
            .filter(|w| !w.is_empty())
            .count();
        if word_count > MAX_WRITE_WORDS {
            return Err(AlphabetError::InputTooLong {
                field: "text".to_owned(),
                limit: MAX_WRITE_WORDS,
            });
        }

        let mut had_substitution = false;
        for sub in &self.substitutions {
            if apply_substitution(&mut chars, sub, &mut trace) {
                had_substitution = true;
            }
        }

        let normalised_text: String = chars.iter().map(|tc| tc.ch).collect();
        let segments = self.segment_chars(&chars)?;

        Ok(SegmentedInput {
            normalised_text,
            segments,
            trace,
            had_substitution,
        })
    }

    fn segment_chars(&self, chars: &[TrackedChar]) -> Result<Vec<Segment>, AlphabetError> {
        let mut out = Vec::with_capacity(chars.len());
        let mut pos = 0usize;

        while pos < chars.len() {
            let tail = &chars[pos..];
            if let Some(matched) = self
                .segments
                .iter()
                .find(|seg| starts_with_chars(tail, &seg.notation_chars))
            {
                let len = matched.notation_chars.len();
                let span = union_span(&tail[..len]);
                out.push(Segment {
                    kind: matched.kind.clone(),
                    span,
                });
                pos += len;
            } else {
                let bad = chars[pos];
                return Err(AlphabetError::UnmappedInput {
                    character: bad.ch,
                    span: bad.span,
                });
            }
        }

        Ok(out)
    }
}

fn compile_substitution(rule: &SubstitutionRule) -> CompiledSubstitution {
    CompiledSubstitution {
        from: rule.from.clone(),
        to: rule.to.clone(),
        from_chars: rule.from.chars().collect(),
        to_chars: rule.to.chars().collect(),
        only_if_absent_chars: rule
            .only_if_absent
            .as_ref()
            .map(|s| s.chars().collect::<Vec<char>>()),
        between_elements: rule.between_elements,
        proposed: rule.proposed,
        note: rule
            .note
            .clone()
            .unwrap_or_else(|| format!("replace '{}' with '{}'", rule.from, rule.to)),
    }
}

fn merge_sound_features(base: &SoundDef, overrides: Option<&FeatureSet>) -> FeatureSet {
    let mut out = FeatureSet {
        height: base.height,
        backness: base.backness,
        round: base.round,
        length: base.length,
        nasal: base.nasal,
        place: base.place,
        manner: base.manner,
        voice: base.voice,
    };
    if let Some(ov) = overrides {
        if ov.height.is_some() {
            out.height = ov.height;
        }
        if ov.backness.is_some() {
            out.backness = ov.backness;
        }
        if ov.round.is_some() {
            out.round = ov.round;
        }
        if ov.length.is_some() {
            out.length = ov.length;
        }
        if ov.nasal.is_some() {
            out.nasal = ov.nasal;
        }
        if ov.place.is_some() {
            out.place = ov.place;
        }
        if ov.manner.is_some() {
            out.manner = ov.manner;
        }
        if ov.voice.is_some() {
            out.voice = ov.voice;
        }
    }
    out
}

fn normalise_nfc_case_with_spans(input: &str, lowercase: bool) -> Vec<TrackedChar> {
    let mut out = Vec::with_capacity(input.len());
    let mut iter = input.char_indices().peekable();

    while let Some((cluster_start, first_ch)) = iter.next() {
        let mut cluster_end = cluster_start + first_ch.len_utf8();
        while let Some(&(next_idx, next_ch)) = iter.peek() {
            if canonical_combining_class(next_ch) == 0 {
                break;
            }
            cluster_end = next_idx + next_ch.len_utf8();
            iter.next();
        }

        let raw = &input[cluster_start..cluster_end];
        if is_nfc(raw) {
            for (rel_idx, ch) in raw.char_indices() {
                let abs_start = cluster_start + rel_idx;
                let span = Span::new(abs_start, abs_start + ch.len_utf8());
                push_cased(ch, span, lowercase, &mut out);
            }
            continue;
        }

        let nfc_chars: Vec<char> = raw.nfc().collect();
        if nfc_chars.len() == 1 {
            let span = Span::new(cluster_start, cluster_end);
            push_cased(nfc_chars[0], span, lowercase, &mut out);
            continue;
        }

        let raw_items: Vec<(char, Span)> = raw
            .char_indices()
            .map(|(rel_idx, ch)| {
                let abs_start = cluster_start + rel_idx;
                (ch, Span::new(abs_start, abs_start + ch.len_utf8()))
            })
            .collect();
        let mut used = vec![false; raw_items.len()];
        let mut trailing_spans = Vec::with_capacity(nfc_chars.len().saturating_sub(1));
        let mut search_from = 1usize;

        for &nfc_ch in &nfc_chars[1..] {
            let found = raw_items
                .iter()
                .enumerate()
                .skip(search_from)
                .find(|(idx, (raw_ch, _))| !used[*idx] && *raw_ch == nfc_ch)
                .or_else(|| {
                    raw_items
                        .iter()
                        .enumerate()
                        .skip(1)
                        .find(|(idx, (raw_ch, _))| !used[*idx] && *raw_ch == nfc_ch)
                });
            if let Some((idx, (_, span))) = found {
                used[idx] = true;
                search_from = idx + 1;
                trailing_spans.push(*span);
            } else {
                trailing_spans.push(Span::new(cluster_start, cluster_end));
            }
        }

        let base_span = used
            .iter()
            .enumerate()
            .filter(|(_, is_used)| !**is_used)
            .map(|(idx, _)| raw_items[idx].1)
            .reduce(|acc, s| Span::new(acc.start.min(s.start), acc.end.max(s.end)))
            .unwrap_or_else(|| Span::new(cluster_start, cluster_end));

        push_cased(nfc_chars[0], base_span, lowercase, &mut out);
        for (&nfc_ch, span) in nfc_chars[1..].iter().zip(trailing_spans) {
            push_cased(nfc_ch, span, lowercase, &mut out);
        }
    }

    out
}

fn push_cased(ch: char, span: Span, lowercase: bool, out: &mut Vec<TrackedChar>) {
    if lowercase {
        for lower_ch in ch.to_lowercase() {
            out.push(TrackedChar { ch: lower_ch, span });
        }
    } else {
        out.push(TrackedChar { ch, span });
    }
}

fn collapse_ascii_spaces(chars: &mut Vec<TrackedChar>) {
    let mut out: Vec<TrackedChar> = Vec::with_capacity(chars.len());
    let mut pending_space: Option<Span> = None;

    for tc in chars.drain(..) {
        if tc.ch == ' ' {
            if !out.is_empty() {
                pending_space = Some(match pending_space {
                    Some(prev) => {
                        Span::new(prev.start.min(tc.span.start), prev.end.max(tc.span.end))
                    }
                    None => tc.span,
                });
            }
        } else {
            if let Some(sp) = pending_space.take() {
                out.push(TrackedChar { ch: ' ', span: sp });
            }
            out.push(tc);
        }
    }

    *chars = out;
}

fn strip_word_leading_asterisks(
    chars: &[TrackedChar],
    trace: &mut Vec<NormaliseStep>,
) -> Vec<TrackedChar> {
    let mut out = Vec::with_capacity(chars.len());
    let mut at_word_start = true;

    for &tc in chars {
        if at_word_start && tc.ch == '*' {
            trace.push(NormaliseStep {
                rule: "normalise.strip_leading_asterisk".to_owned(),
                note: "Removed leading reconstruction asterisk.".to_owned(),
                before: "*".to_owned(),
                after: String::new(),
                span: tc.span,
                proposed: false,
                is_substitution: false,
            });
            at_word_start = false;
            continue;
        }
        at_word_start = tc.ch == ' ';
        out.push(tc);
    }

    out
}

fn apply_substitution(
    chars: &mut Vec<TrackedChar>,
    sub: &CompiledSubstitution,
    trace: &mut Vec<NormaliseStep>,
) -> bool {
    if let Some(absent_chars) = &sub.only_if_absent_chars
        && contains_chars(chars, absent_chars)
    {
        return false;
    }

    let pat_len = sub.from_chars.len();
    if pat_len == 0 || chars.len() < pat_len {
        return false;
    }

    let mut applied = false;
    let mut out = Vec::with_capacity(chars.len());
    let mut i = 0usize;

    while i < chars.len() {
        let can_match = starts_with_chars(&chars[i..], &sub.from_chars)
            && (!sub.between_elements
                || (i > 0
                    && is_element_char(chars[i - 1].ch)
                    && i + pat_len < chars.len()
                    && is_element_char(chars[i + pat_len].ch)));

        if can_match {
            let span = union_span(&chars[i..i + pat_len]);
            trace.push(NormaliseStep {
                rule: format!("normalise.{}", sub.from),
                note: sub.note.clone(),
                before: sub.from.clone(),
                after: sub.to.clone(),
                span,
                proposed: sub.proposed,
                is_substitution: true,
            });
            for &ch in &sub.to_chars {
                out.push(TrackedChar { ch, span });
            }
            applied = true;
            i += pat_len;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }

    if applied {
        *chars = out;
    }
    applied
}

fn is_element_char(ch: char) -> bool {
    ch != ' ' && ch != '+'
}

fn starts_with_chars(haystack: &[TrackedChar], needle: &[char]) -> bool {
    haystack.len() >= needle.len()
        && haystack
            .iter()
            .zip(needle.iter())
            .all(|(tc, ch)| tc.ch == *ch)
}

fn contains_chars(haystack: &[TrackedChar], needle: &[char]) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return false;
    }
    haystack
        .windows(needle.len())
        .any(|win| win.iter().zip(needle.iter()).all(|(tc, ch)| tc.ch == *ch))
}

fn union_span(slice: &[TrackedChar]) -> Span {
    let mut start = usize::MAX;
    let mut end = 0usize;
    for tc in slice {
        start = start.min(tc.span.start);
        end = end.max(tc.span.end);
    }
    Span::new(start, end)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use unicode_normalization::UnicodeNormalization;

    use crate::error::{AlphabetError, Span};
    use crate::model::{Boundary, FeatureSet, SegmentLength, SoundClass, YesNo};
    use crate::phonology::{MAX_WRITE_CHARS, MAX_WRITE_WORDS, Segment, SegmentKind};
    use crate::{Alphabet, Alphabet as EngineAlphabet};

    fn builtin_segment(input: &str) -> Result<super::SegmentedInput, AlphabetError> {
        EngineAlphabet::builtin().normalise_and_segment("gem-pro.wiktionary", input)
    }

    fn sound_summary(seg: &Segment) -> (String, Option<SegmentLength>, Option<YesNo>, Span) {
        match &seg.kind {
            SegmentKind::Sound { id, features, .. } => {
                (id.clone(), features.length, features.nasal, seg.span)
            }
            SegmentKind::Boundary(Boundary::Word) => ("#".to_owned(), None, None, seg.span),
            SegmentKind::Boundary(Boundary::Element) => ("+".to_owned(), None, None, seg.span),
        }
    }

    fn sound_ids_and_features(
        segments: &[Segment],
    ) -> Vec<(
        String,
        SoundClassOrBoundary,
        Option<SegmentLength>,
        Option<YesNo>,
    )> {
        segments
            .iter()
            .map(|seg| match &seg.kind {
                SegmentKind::Sound {
                    id,
                    class,
                    features,
                } => (
                    id.clone(),
                    SoundClassOrBoundary::Class(*class),
                    features.length,
                    features.nasal,
                ),
                SegmentKind::Boundary(b) => (
                    match b {
                        Boundary::Word => "#".to_owned(),
                        Boundary::Element => "+".to_owned(),
                    },
                    SoundClassOrBoundary::Boundary(*b),
                    None,
                    None,
                ),
            })
            .collect()
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum SoundClassOrBoundary {
        Class(SoundClass),
        Boundary(Boundary),
    }

    #[test]
    fn segments_spec_examples_with_exact_caller_spans() {
        let segs = builtin_segment("*hundaz").unwrap();
        assert_eq!(segs.normalised_text, "hundaz");
        assert!(!segs.had_substitution);
        assert_eq!(segs.trace.len(), 1);
        assert_eq!(segs.trace[0].before, "*");
        assert_eq!(segs.trace[0].after, "");
        assert_eq!(segs.trace[0].span, Span::new(0, 1));
        assert_eq!(
            segs.segments.iter().map(sound_summary).collect::<Vec<_>>(),
            vec![
                (
                    "x".into(),
                    Some(SegmentLength::Short),
                    None,
                    Span::new(1, 2)
                ),
                (
                    "u".into(),
                    Some(SegmentLength::Short),
                    Some(YesNo::No),
                    Span::new(2, 3)
                ),
                (
                    "n".into(),
                    Some(SegmentLength::Short),
                    None,
                    Span::new(3, 4)
                ),
                (
                    "d".into(),
                    Some(SegmentLength::Short),
                    None,
                    Span::new(4, 5)
                ),
                (
                    "a".into(),
                    Some(SegmentLength::Short),
                    Some(YesNo::No),
                    Span::new(5, 6)
                ),
                (
                    "z".into(),
                    Some(SegmentLength::Short),
                    None,
                    Span::new(6, 7)
                ),
            ]
        );

        let compound = builtin_segment("*hlewa-gastiz").unwrap();
        assert_eq!(compound.normalised_text, "hlewa+gastiz");
        assert!(compound.had_substitution);
        let plus_pos = 6..7; // "*hlewa" = 6 bytes, '-' at 6..7
        assert_eq!(
            compound.segments[5].kind,
            SegmentKind::Boundary(Boundary::Element)
        );
        assert_eq!(
            compound.segments[5].span,
            Span::new(plus_pos.start, plus_pos.end)
        );
        assert_eq!(
            compound.segments,
            builtin_segment("*hlewa+gastiz").unwrap().segments
        );
    }

    #[test]
    fn wiktionary_ringe_kroonen_and_typing_variants_produce_identical_sounds() {
        let equivalence_groups: &[&[&str]] = &[
            // *þurisaz: thorn vs th vs uppercase
            &["*þurisaz", "*thurisaz", "*ÞURISAZ", "THURISAZ"],
            // *fadēr: Wiktionary d vs Ringe ð vs Kroonen đ
            &["*fadēr", "*faðēr", "*fađēr", "*FADĒR"],
            // *gebaną: Wiktionary vs Kroonen ƀ + ã
            &["*gebaną", "*geƀaną", "*geƀanã", "Geƀaną"],
            // *dagaz / *agaz: g vs Kroonen ǥ vs IPA ɣ
            &["*dagaz", "*daǥaz", "*daɣaz"],
            // *mēkijaz: ē vs ē₁ vs ē1 vs Kroonen ǣ
            &["*mēkijaz", "*mē₁kijaz", "*mē1kijaz", "*mǣkijaz", "*MǢKIJAZ"],
            // *hē₂r: subscript vs typing substitute
            &["*hē₂r", "*hē2r", "*HĒ₂R", "*HĒ2R"],
            // *hwat: hw vs Gothic hwair ƕ
            &["*hwat", "*ƕat", "*ǶAT", "HWAT"],
            // *kwemaną: kw vs handbook q
            &["*kwemaną", "*qemaną", "*QEMANĄ"],
            // *tawidô: circumflex ô vs macron+circumflex ō̂ vs reverse ô̄
            &["*tawidô", "*tawidō̂", "*tawidô̄", "*TAWIDÔ"],
            // *tungǭ: ogonek+macron ǭ vs tilde+macron ō̃ / ȭ
            &["*tungǭ", "*tungō̃", "*tungȭ"],
            // *gebǫ̂: ogonek+circumflex ǫ̂ vs ǭ̂ vs ƀ + õ̂ / ỗ
            &["*gebǫ̂", "*gebǭ̂", "*geƀõ̂", "*geƀỗ"],
            // *handų: ogonek ų vs tilde ũ
            &["*handų", "*handũ"],
            // *agalaitį̄: ogonek+macron į̄ vs tilde+macron ī̃ / ĩ̄
            &["*agalaitį̄", "*agalaitī̃", "*agalaitĩ̄"],
            // *hwandê: circumflex ê vs macron+circumflex ē̂ vs reverse ê̄ vs ƕ
            &["*hwandê", "*hwandē̂", "*hwandê̄", "*ƕandê"],
        ];

        for group in equivalence_groups {
            let expected = sound_ids_and_features(&builtin_segment(group[0]).unwrap().segments);
            for variant in &group[1..] {
                let actual = sound_ids_and_features(&builtin_segment(variant).unwrap().segments);
                assert_eq!(
                    actual, expected,
                    "variant '{}' diverged from canonical '{}'",
                    variant, group[0]
                );
            }
        }
    }

    #[test]
    fn th_substitution_respects_only_if_absent_thorn() {
        let with_th_only = builtin_segment("*thurisaz").unwrap();
        assert_eq!(with_th_only.normalised_text, "þurisaz");
        assert!(with_th_only.had_substitution);
        assert_eq!(with_th_only.segments[0].span, Span::new(1, 3));

        // When input already contains thorn (even uppercase Þ), `th` is preserved as t + h.
        let with_thorn_and_th = builtin_segment("*Þat-th").unwrap();
        assert_eq!(with_thorn_and_th.normalised_text, "þat+th");
        assert_eq!(
            sound_ids_and_features(&with_thorn_and_th.segments)
                .into_iter()
                .map(|(id, ..)| id)
                .collect::<Vec<_>>(),
            vec!["θ", "a", "t", "+", "t", "x"]
        );
    }

    #[test]
    fn nfd_inputs_preserve_exact_caller_byte_spans_and_equal_nfc() {
        // "*fā\u{0302}" / "*ō\u{0328}\u{0304}" / "*ā̃" / NFD variants
        let cases = [
            ("*ō\u{0302}þala", "*\u{00F4}þala"),
            ("*o\u{0304}\u{0302}þala", "*\u{00F4}þala"),
            ("*o\u{0328}\u{0302}", "*\u{01EB}\u{0302}"),
            ("*o\u{0302}\u{0328}", "*\u{01EB}\u{0302}"),
            ("*tawido\u{0304}", "*tawidō"),
            ("*a\u{0304}hwo\u{0304}", "*āhwō"),
            ("*tungo\u{0328}\u{0304}", "*tungǭ"),
            ("*agalaiti\u{0328}\u{0304}", "*agalaitį̄"),
            ("*O\u{0328}\u{0302}", "*\u{01EB}\u{0302}"),
        ];

        for (nfd_like, nfc) in cases {
            let nfd_res = builtin_segment(nfd_like).unwrap();
            let nfc_res = builtin_segment(nfc).unwrap();
            assert_eq!(
                nfd_res.normalised_text, nfc_res.normalised_text,
                "{nfd_like}"
            );
            assert_eq!(
                sound_ids_and_features(&nfd_res.segments),
                sound_ids_and_features(&nfc_res.segments),
                "{nfd_like}"
            );
            // Total non-asterisk segment span covers the entire rest of the caller's bytes.
            let first = nfd_res.segments.first().unwrap().span;
            let last = nfd_res.segments.last().unwrap().span;
            assert_eq!(first.start, 1, "expected after leading '*' in {nfd_like:?}");
            assert_eq!(
                last.end,
                nfd_like.len(),
                "expected caller end byte in {nfd_like:?}"
            );
        }

        // Exact span check inside an NFD multi-character word:
        // "*" (0..1) + "h" (1..2) + "a\u{0304}" (2..5) + "l" (5..6)
        let nfd_word = "*ha\u{0304}l";
        let res = builtin_segment(nfd_word).unwrap();
        assert_eq!(res.segments[0].span, Span::new(1, 2));
        assert_eq!(res.segments[1].span, Span::new(2, 5));
        assert_eq!(res.segments[2].span, Span::new(5, 6));
    }

    #[test]
    fn unmapped_input_and_combining_mark_spans_match_caller_bytes() {
        // NFC precomposed unmapped char
        let err_nfc = builtin_segment("ä").unwrap_err();
        assert_eq!(
            err_nfc,
            AlphabetError::UnmappedInput {
                character: 'ä',
                span: Span::new(0, 2),
            }
        );

        // NFD decomposed unmapped char: normalises to NFC 'ä' covering caller bytes 0..3
        let err_nfd = builtin_segment("a\u{0308}").unwrap_err();
        assert_eq!(
            err_nfd,
            AlphabetError::UnmappedInput {
                character: 'ä',
                span: Span::new(0, 3),
            }
        );

        // NFC valid vowel followed by unmapped combining mark: reports the combining mark at 1..3
        let err_mark = builtin_segment("a\u{0331}").unwrap_err();
        assert_eq!(
            err_mark,
            AlphabetError::UnmappedInput {
                character: '\u{0331}',
                span: Span::new(1, 3),
            }
        );

        // Mixed prefix + NFD invalid cluster + trailing combining mark
        let err_mixed = builtin_segment("*ka\u{0308}\u{0331}").unwrap_err();
        assert_eq!(
            err_mixed,
            AlphabetError::UnmappedInput {
                character: 'ä',
                span: Span::new(2, 5),
            }
        );

        // Leading/trailing/stray hyphens not between elements are rejected with exact span.
        let err_suffix_hyphen = builtin_segment("-drê").unwrap_err();
        assert_eq!(
            err_suffix_hyphen,
            AlphabetError::UnmappedInput {
                character: '-',
                span: Span::new(0, 1),
            }
        );

        // Non-ASCII space (tab) returns UnmappedInput with exact span.
        let err_tab = builtin_segment("a\tb").unwrap_err();
        assert_eq!(
            err_tab,
            AlphabetError::UnmappedInput {
                character: '\t',
                span: Span::new(1, 2),
            }
        );
    }

    #[test]
    fn empty_input_and_limits_enforced_per_spec() {
        for empty in ["", "   ", "*", " *  * "] {
            assert_eq!(
                builtin_segment(empty).unwrap_err(),
                AlphabetError::EmptyInput,
                "expected EmptyInput for {empty:?}"
            );
        }

        let too_many_chars = "a".repeat(MAX_WRITE_CHARS + 1);
        assert_eq!(
            builtin_segment(&too_many_chars).unwrap_err(),
            AlphabetError::InputTooLong {
                field: "text".to_owned(),
                limit: MAX_WRITE_CHARS,
            }
        );

        let max_chars_ok = "a".repeat(MAX_WRITE_CHARS);
        assert_eq!(
            builtin_segment(&max_chars_ok).unwrap().segments.len(),
            MAX_WRITE_CHARS
        );

        let words_33 = vec!["a"; MAX_WRITE_WORDS + 1].join(" ");
        assert_eq!(
            builtin_segment(&words_33).unwrap_err(),
            AlphabetError::InputTooLong {
                field: "text".to_owned(),
                limit: MAX_WRITE_WORDS,
            }
        );

        let words_32 = vec!["a"; MAX_WRITE_WORDS].join(" ");
        assert_eq!(builtin_segment(&words_32).unwrap().segments.len(), 32 + 31);
    }

    #[test]
    fn segments_multiword_and_special_pgmc_units() {
        // Multiword with leading asterisks and multiple spaces
        let phrase = builtin_segment("  *ek   *hlewagastiz  ").unwrap();
        assert_eq!(phrase.normalised_text, "ek hlewagastiz");
        assert!(
            phrase
                .segments
                .iter()
                .any(|s| s.kind == SegmentKind::Boundary(Boundary::Word)
                    && s.span == Span::new(5, 8))
        );

        // Velar nasal symbol direct input & consonant/vowel features check
        let velar = builtin_segment("ŋ").unwrap();
        assert_eq!(velar.segments.len(), 1);
        match &velar.segments[0].kind {
            SegmentKind::Sound {
                id,
                class,
                features,
            } => {
                assert_eq!(id, "ŋ");
                assert_eq!(*class, SoundClass::Consonant);
                assert_eq!(
                    *features,
                    FeatureSet {
                        place: Some(crate::Place::Velar),
                        manner: Some(crate::Manner::Nasal),
                        voice: Some(YesNo::Yes),
                        length: Some(SegmentLength::Short),
                        ..FeatureSet::default()
                    }
                );
            }
            other => panic!("expected Sound, got {other:?}"),
        }

        // Overlong nasal ǫ̂ features check
        let ovl = builtin_segment("ǫ̂").unwrap();
        assert_eq!(ovl.segments.len(), 1);
        match &ovl.segments[0].kind {
            SegmentKind::Sound { id, features, .. } => {
                assert_eq!(id, "o");
                assert_eq!(features.length, Some(SegmentLength::Overlong));
                assert_eq!(features.nasal, Some(YesNo::Yes));
            }
            other => panic!("expected Sound, got {other:?}"),
        }
    }

    #[test]
    fn all_documented_kaikki_sample_lemmas_segment() {
        let samples = [
            "ab",
            "abagebaną",
            "abisōdaz",
            "agalaitį̄",
            "aldijǫ̂ barnō",
            "ana handų ganganą",
            "hē₂r",
            "Wē₂landuz",
            "hidrê",
            "hwadrê",
            "hwandê",
            "simlê",
            "þadrê",
            "āhwijaz",
            "tawidō",
            "hlewagastiz",
            "hlewa-gastiz",
            "hlewa+gastiz",
            "ingwaz",
            "hundaz",
            "swerdą",
            "mēkijaz",
            "hildiz",
            "þurisaz",
        ];
        for sample in samples {
            let res = builtin_segment(sample)
                .unwrap_or_else(|e| panic!("failed to segment sample '{sample}': {e}"));
            assert!(!res.segments.is_empty(), "empty segments for '{sample}'");
        }
    }

    #[test]
    fn alphabet_helper_exposes_direct_normalise_and_segment() {
        let alpha = Alphabet::builtin();
        let res = alpha
            .normalise_and_segment("gem-pro.wiktionary", "*hwat")
            .unwrap();
        assert_eq!(res.segments.len(), 3);
        assert_eq!(res.segments[0].span, Span::new(1, 3));
    }

    proptest! {
        #[test]
        fn nfc_nfd_and_case_equivalents_yield_identical_segments_and_full_spans(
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
                1..20
            ),
            with_asterisk in any::<bool>(),
            uppercase in any::<bool>(),
            use_nfd in any::<bool>(),
        ) {
            let canonical_word = units.concat();
            let mut caller = if uppercase {
                canonical_word.to_uppercase()
            } else {
                canonical_word.clone()
            };
            if use_nfd {
                caller = caller.nfd().collect();
            }
            if with_asterisk {
                caller.insert(0, '*');
            }

            let base_res = builtin_segment(&canonical_word).unwrap();
            let test_res = builtin_segment(&caller).unwrap();
            prop_assert_eq!(
                sound_ids_and_features(&test_res.segments),
                sound_ids_and_features(&base_res.segments)
            );
            let expected_start = usize::from(with_asterisk);
            prop_assert_eq!(test_res.segments.first().unwrap().span.start, expected_start);
            prop_assert_eq!(test_res.segments.last().unwrap().span.end, caller.len());
            for seg in &test_res.segments {
                prop_assert!(seg.span.start < seg.span.end);
                prop_assert!(seg.span.end <= caller.len());
            }
        }
    }
}
