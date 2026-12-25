//! High-level writer pipeline turning language notation into script renderings.

use std::collections::{BTreeMap, BTreeSet};

use crate::Alphabet;
use crate::error::{AlphabetError, Span};
use crate::model::{
    Basis, Boundary, Direction, LetterDef, OrthographyProfile, PairingInfo, ProfileRef, RuleMode,
    ScriptFile, Separator,
};
use crate::rulepack::MAX_ALTERNATIVES_LIMIT;
use crate::rules::{
    RuleLookup, Segment, SegmentKind, Stage, TraceStep, apply_rules, ensure_all_mapped,
};

/// Input options for [`Alphabet::write`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WriteRequest<'a> {
    /// Text in the pairing's phonology notation (NFC or NFD, optional leading `*`).
    pub text: &'a str,
    /// Pairing identifier (for example `"gem-pro.elder-futhark"`).
    pub pairing: &'a str,
    /// Word separator override (`None` uses the pairing default).
    pub separator: Option<Separator>,
    /// Writing direction hint override (`None` uses the pairing default).
    pub direction: Option<Direction>,
    /// Maximum number of distinct alternative renderings to return (`0..=16`).
    pub max_alternatives: u8,
    /// Whether to populate [`Rendering::trace`].
    pub trace: bool,
}

impl<'a> WriteRequest<'a> {
    /// Creates a write request using pairing defaults for separator and direction,
    /// `max_alternatives = 4`, and `trace = false`.
    pub const fn new(text: &'a str, pairing: &'a str) -> Self {
        Self {
            text,
            pairing,
            separator: None,
            direction: None,
            max_alternatives: 4,
            trace: false,
        }
    }
}

/// Resolved profile IDs and semantic versions attached to a [`Rendering`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairingRef {
    /// Pairing identifier.
    pub id: String,
    /// Phonology profile ID and version.
    pub phonology: ProfileRef,
    /// Orthography profile ID and version.
    pub orthography: ProfileRef,
    /// Transliteration profile ID and version.
    pub transliteration: ProfileRef,
}

/// Single rendered glyph tracing back to its script letter and caller input span.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Glyph {
    /// Script letter identifier (for example `"elder.hagalaz"`).
    pub letter: String,
    /// Primary Unicode character if encoded.
    pub char: Option<char>,
    /// Optional variant shape identifier.
    pub variant: Option<String>,
    /// Byte span in the caller's original input text.
    pub input_span: Span,
}

/// Rule activation toggle applied to produce an [`Alternative`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleToggle {
    /// Identifier of the toggled rule.
    pub rule: String,
    /// Whether the rule was switched on (`true`) or off (`false`) compared to default.
    pub active: bool,
}

/// Alternative spelling produced by toggling `default` and `variant` rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alternative {
    /// Unicode runes for the alternative spelling, in logical order.
    pub text: String,
    /// Standard Latin transliteration of `text`.
    pub transliteration: String,
    /// Rule toggles distinguishing this alternative from the main rendering.
    pub toggled: Vec<RuleToggle>,
}

/// Classification of non-fatal warnings emitted during writing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum WarningKind {
    /// Rendered letter is first attested later than the start of the orthography period.
    UnattestedInPeriod,
    /// Rendered letter has a disputed sound value in the script table.
    DisputedSoundValue,
    /// Input text triggered a normalisation substitution before segmentation.
    InputSubstitution,
    /// Rendered script shares Unicode code points with another variant and needs a font.
    FontRequired,
    /// Orthography rule fired with an explanatory note (for example r vs ʀ ambiguity).
    RuleNote,
}

/// Non-fatal diagnostic warning attached to a [`Rendering`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Warning {
    /// Warning classification.
    pub kind: WarningKind,
    /// Plain-English explanation of the warning.
    pub message: String,
    /// Related letter or rule identifier, if applicable.
    pub subject: Option<String>,
    /// Related caller input byte span, if applicable.
    pub span: Option<Span>,
}

/// Complete output produced by [`Alphabet::write`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendering {
    /// Rendered Unicode runes in logical order.
    pub text: String,
    /// Standard Latin transliteration of `text`.
    pub transliteration: String,
    /// Rendered glyphs with letter IDs and caller byte spans.
    pub glyphs: Vec<Glyph>,
    /// Distinct alternative renderings within the requested limit.
    pub alternatives: Vec<Alternative>,
    /// Ordered trace steps (populated when `WriteRequest::trace` is `true`).
    pub trace: Vec<TraceStep>,
    /// Non-fatal warnings for substitutions, disputed letters, or period coverage.
    pub warnings: Vec<Warning>,
    /// Pairing and profile IDs and semantic versions used to produce this rendering.
    pub pairing: PairingRef,
    /// Content version of the rule pack used to produce this rendering.
    pub rule_pack_version: String,
    /// Explanatory basis metadata and text.
    pub basis: Basis,
    /// Writing direction hint for renderers (text itself is always in logical order).
    pub direction: Direction,
}

/// Executes the full write pipeline for `req` against `alphabet`.
pub(crate) fn write(
    alphabet: &Alphabet,
    req: &WriteRequest<'_>,
) -> Result<Rendering, AlphabetError> {
    if req.max_alternatives > MAX_ALTERNATIVES_LIMIT {
        return Err(AlphabetError::InputTooLong {
            field: "max_alternatives".to_owned(),
            limit: usize::from(MAX_ALTERNATIVES_LIMIT),
        });
    }

    let pairing = alphabet
        .pairings()
        .iter()
        .find(|p| p.id == req.pairing)
        .ok_or_else(|| AlphabetError::UnknownPairing {
            id: req.pairing.to_owned(),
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

    let phon_run = alphabet.run_phonology(&pairing.phonology.id, req.text, true)?;
    let lookup = RuleLookup::with_script(alphabet.sounds(), script);
    let letter_map: BTreeMap<&str, &LetterDef> =
        crate::model::map_of(script.letter.iter().map(|l| (l.id.as_str(), l)));

    let has_warning_rules = ortho.rule.iter().any(|r| r.warning.is_some());
    let empty_toggles = BTreeSet::new();
    let (main_segments, ortho_trace) = apply_rules(
        &ortho.rule,
        phon_run.segments.clone(),
        &lookup,
        &empty_toggles,
        req.trace || has_warning_rules,
    )?;
    ensure_all_mapped(&ortho.id, &main_segments)?;

    let effective_separator = req.separator.unwrap_or(pairing.defaults.separator);
    let direction = if let Some(dir_rule) = &ortho.direction {
        match req.direction {
            Some(requested) => {
                if !dir_rule.supported.contains(&requested) {
                    return Err(AlphabetError::UnsupportedDirection {
                        direction: requested,
                        profile: ortho.id.clone(),
                    });
                }
                requested
            }
            None => dir_rule.default,
        }
    } else {
        req.direction.unwrap_or(pairing.defaults.direction)
    };
    let rendered_main = render_segments(
        alphabet,
        script,
        &letter_map,
        &main_segments,
        req.separator.is_some(),
        effective_separator,
    )?;

    let mut trace = Vec::new();
    if req.trace {
        trace.extend(phon_run.trace.iter().cloned());
        trace.extend(ortho_trace.iter().cloned());
        if let Some(requested_sep) = req.separator {
            let sep_label = separator_trace_label(requested_sep);
            for step in &mut trace {
                if step.stage == Stage::Separator && step.rule.ends_with(".separator") {
                    step.after = sep_label.to_owned();
                }
            }
        }
    }

    let warnings = collect_warnings(
        script,
        ortho,
        &letter_map,
        &phon_run.trace,
        &ortho_trace,
        &rendered_main.glyphs,
    );
    let alternatives = generate_alternatives(
        alphabet,
        pairing,
        ortho,
        script,
        &letter_map,
        &lookup,
        &phon_run.segments,
        req.separator.is_some(),
        effective_separator,
        &rendered_main.text,
        req.max_alternatives,
    )?;

    Ok(Rendering {
        text: rendered_main.text,
        transliteration: rendered_main.transliteration,
        glyphs: rendered_main.glyphs,
        alternatives,
        trace,
        warnings,
        pairing: PairingRef {
            id: pairing.id.clone(),
            phonology: pairing.phonology.clone(),
            orthography: pairing.orthography.clone(),
            transliteration: pairing.transliteration.clone(),
        },
        rule_pack_version: alphabet.rule_pack_version().to_owned(),
        basis: pairing.basis.clone(),
        direction,
    })
}

struct RenderedOutput {
    text: String,
    transliteration: String,
    glyphs: Vec<Glyph>,
}

fn render_segments(
    alphabet: &Alphabet,
    script: &ScriptFile,
    letter_map: &BTreeMap<&str, &LetterDef>,
    segments: &[Segment],
    separator_overridden: bool,
    effective_separator: Separator,
) -> Result<RenderedOutput, AlphabetError> {
    let mut text = String::new();
    let mut fallback_translit = String::new();
    let mut glyphs = Vec::new();
    let mut all_letters_coded = true;

    for seg in segments {
        match &seg.kind {
            SegmentKind::Letter { id } => {
                let def = letter_map
                    .get(id.as_str())
                    .ok_or_else(|| AlphabetError::RulePack {
                        detail: format!("unknown letter '{id}' in script '{}'", script.id),
                    })?;
                if let Some(ch_str) = &def.char {
                    text.push_str(ch_str);
                } else {
                    all_letters_coded = false;
                }
                fallback_translit.push_str(&def.translit);
                let ch = def.char.as_deref().and_then(single_char);
                glyphs.push(Glyph {
                    letter: def.id.clone(),
                    char: ch,
                    variant: None,
                    input_span: seg.span,
                });
            }
            SegmentKind::Separator(rule_sep) => {
                let sep = if separator_overridden {
                    effective_separator
                } else {
                    *rule_sep
                };
                if let Some(ch) = sep.as_rune_char() {
                    text.push(ch);
                }
                fallback_translit.push_str(sep.as_translit_str());
            }
            SegmentKind::Boundary(Boundary::Word) => {
                if let Some(ch) = effective_separator.as_rune_char() {
                    text.push(ch);
                }
                fallback_translit.push_str(effective_separator.as_translit_str());
            }
            SegmentKind::Boundary(Boundary::Element) => {}
            SegmentKind::Sound { id, .. } => {
                return Err(AlphabetError::RulePack {
                    detail: format!("unmapped sound '{id}' reached renderer"),
                });
            }
        }
    }

    let transliteration = if all_letters_coded {
        alphabet.transliterate(&script.id, &text)?
    } else {
        fallback_translit
    };

    Ok(RenderedOutput {
        text,
        transliteration,
        glyphs,
    })
}

fn collect_warnings(
    script: &ScriptFile,
    ortho: &OrthographyProfile,
    letter_map: &BTreeMap<&str, &LetterDef>,
    norm_trace: &[TraceStep],
    ortho_trace: &[TraceStep],
    glyphs: &[Glyph],
) -> Vec<Warning> {
    let mut warnings = Vec::new();

    if let Some(font_note) = &script.font_note {
        warnings.push(Warning {
            kind: WarningKind::FontRequired,
            message: font_note.clone(),
            subject: Some(script.id.clone()),
            span: None,
        });
    }

    for step in norm_trace {
        // Stripping '*' / '-' edge markers and replacing compound '-' with '+' are structural
        // boundary normalisation rather than spelling substitutions.
        if step.stage == Stage::Normalise && !step.after.is_empty() && step.rule != "normalise.-" {
            warnings.push(Warning {
                kind: WarningKind::InputSubstitution,
                message: format!(
                    "Input substitution '{}' -> '{}' ({}).",
                    step.before, step.after, step.note
                ),
                subject: Some(step.rule.clone()),
                span: Some(step.span),
            });
        }
    }

    let mut warned_rules = BTreeSet::new();
    for step in ortho_trace {
        if let Some(rule) = ortho.rule.iter().find(|r| r.id == step.rule)
            && let Some(msg) = &rule.warning
            && warned_rules.insert(rule.id.as_str())
        {
            warnings.push(Warning {
                kind: WarningKind::RuleNote,
                message: msg.clone(),
                subject: Some(rule.id.clone()),
                span: Some(step.span),
            });
        }
    }

    let mut warned_unattested = BTreeSet::new();
    let mut warned_disputed = BTreeSet::new();
    for glyph in glyphs {
        if let Some(def) = letter_map.get(glyph.letter.as_str()) {
            if let Some(first_year) = def.first_attested
                && first_year > ortho.period.from
                && warned_unattested.insert(def.id.as_str())
            {
                warnings.push(Warning {
                    kind: WarningKind::UnattestedInPeriod,
                    message: format!(
                        "Letter '{}' (first attested ~{first_year}) is not attested across the full '{}' period ({}..={}).",
                        def.id, ortho.id, ortho.period.from, ortho.period.to
                    ),
                    subject: Some(def.id.clone()),
                    span: Some(glyph.input_span),
                });
            }
            if def.disputed && warned_disputed.insert(def.id.as_str()) {
                warnings.push(Warning {
                    kind: WarningKind::DisputedSoundValue,
                    message: format!("Letter '{}' has a disputed historical sound value.", def.id),
                    subject: Some(def.id.clone()),
                    span: Some(glyph.input_span),
                });
            }
        }
    }

    warnings
}

#[allow(clippy::too_many_arguments)]
fn generate_alternatives(
    alphabet: &Alphabet,
    _pairing: &PairingInfo,
    ortho: &OrthographyProfile,
    script: &ScriptFile,
    letter_map: &BTreeMap<&str, &LetterDef>,
    lookup: &RuleLookup<'_>,
    phonology_segments: &[Segment],
    separator_overridden: bool,
    effective_separator: Separator,
    main_text: &str,
    max_alternatives: u8,
) -> Result<Vec<Alternative>, AlphabetError> {
    let limit = usize::from(max_alternatives);
    if limit == 0 {
        return Ok(Vec::new());
    }

    let mut candidates: Vec<(Option<&str>, Vec<RuleToggle>)> = Vec::new();
    for rule in &ortho.rule {
        match rule.mode {
            RuleMode::Variant => {
                candidates.push((
                    rule.replaces.as_deref(),
                    vec![RuleToggle {
                        rule: rule.id.clone(),
                        active: true,
                    }],
                ));
            }
            RuleMode::Default => {
                // Switching a default rule off also switches on every variant rule that explicitly
                // declares `replaces = "<default id>"` so disabling a default rule never falls
                // through to a disallowed hybrid spelling (such as `eld.ng` -> `ᛜᚷ`).
                let mut group: Vec<RuleToggle> = ortho
                    .rule
                    .iter()
                    .filter(|other| {
                        other.mode == RuleMode::Variant
                            && other.replaces.as_deref() == Some(rule.id.as_str())
                    })
                    .map(|variant| RuleToggle {
                        rule: variant.id.clone(),
                        active: true,
                    })
                    .collect();
                group.push(RuleToggle {
                    rule: rule.id.clone(),
                    active: false,
                });
                candidates.push((Some(rule.id.as_str()), group));
            }
            RuleMode::Always => {}
        }
    }

    let mut seen_texts = BTreeSet::new();
    seen_texts.insert(main_text.to_owned());
    let mut alternatives = Vec::new();

    // 1. Toggle one choice at a time in rule order.
    for (_, group) in &candidates {
        if alternatives.len() >= limit {
            break;
        }
        try_push_alternative(
            alphabet,
            ortho,
            script,
            letter_map,
            lookup,
            phonology_segments,
            separator_overridden,
            effective_separator,
            group,
            &mut seen_texts,
            &mut alternatives,
        )?;
    }

    // 2. Toggle pairs of disjoint choices in rule order.
    for i in 0..candidates.len() {
        if alternatives.len() >= limit {
            break;
        }
        for j in (i + 1)..candidates.len() {
            if alternatives.len() >= limit {
                break;
            }
            let (rep_a, group_a) = &candidates[i];
            let (rep_b, group_b) = &candidates[j];
            if rep_a.is_some() && rep_a == rep_b {
                continue;
            }
            if group_a
                .iter()
                .any(|ta| group_b.iter().any(|tb| tb.rule == ta.rule))
            {
                continue;
            }
            let mut combined = Vec::with_capacity(group_a.len() + group_b.len());
            combined.extend(group_a.iter().cloned());
            combined.extend(group_b.iter().cloned());
            try_push_alternative(
                alphabet,
                ortho,
                script,
                letter_map,
                lookup,
                phonology_segments,
                separator_overridden,
                effective_separator,
                &combined,
                &mut seen_texts,
                &mut alternatives,
            )?;
        }
    }

    Ok(alternatives)
}

#[allow(clippy::too_many_arguments)]
fn try_push_alternative(
    alphabet: &Alphabet,
    ortho: &OrthographyProfile,
    script: &ScriptFile,
    letter_map: &BTreeMap<&str, &LetterDef>,
    lookup: &RuleLookup<'_>,
    phonology_segments: &[Segment],
    separator_overridden: bool,
    effective_separator: Separator,
    toggles: &[RuleToggle],
    seen_texts: &mut BTreeSet<String>,
    out: &mut Vec<Alternative>,
) -> Result<(), AlphabetError> {
    let toggled_ids: BTreeSet<&str> = toggles.iter().map(|t| t.rule.as_str()).collect();
    let (segments, _) = apply_rules(
        &ortho.rule,
        phonology_segments.to_vec(),
        lookup,
        &toggled_ids,
        false,
    )?;
    if ensure_all_mapped(&ortho.id, &segments).is_err() {
        return Ok(());
    }
    let rendered = render_segments(
        alphabet,
        script,
        letter_map,
        &segments,
        separator_overridden,
        effective_separator,
    )?;
    if seen_texts.insert(rendered.text.clone()) {
        out.push(Alternative {
            text: rendered.text,
            transliteration: rendered.transliteration,
            toggled: toggles.to_vec(),
        });
    }
    Ok(())
}

fn single_char(s: &str) -> Option<char> {
    let mut chars = s.chars();
    let ch = chars.next()?;
    if chars.next().is_none() {
        Some(ch)
    } else {
        None
    }
}

const fn separator_trace_label(sep: Separator) -> &'static str {
    match sep {
        Separator::None => "<none>",
        Separator::Space => "<space>",
        Separator::SingleDot => "᛫",
        Separator::DoubleDot => "᛬",
        Separator::Cross => "᛭",
    }
}
