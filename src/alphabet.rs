//! Core immutable `Alphabet` handle and runtime rule pack loader.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use crate::error::AlphabetError;
use crate::model::{
    Basis, BasisDef, OrthographyProfile, PairingInfo, PhonologyProfile, ProfileRef,
    ResolvedRuneLink, RulePackPayload, RuneLinkDef, RuneLinkDirection, ScriptFile, ScriptInfo,
    SoundDef, SourceDef, TranslitProfile,
};
use crate::phonology::{
    PhonologyNormaliser, PhonologyUnit, PhonologyUnitKind, SegmentedInput, SegmentedPhonology,
};
use crate::reader::{Lexicon, ReadRequest, Reading, read as execute_read};
use crate::rulepack::decode_rule_pack;
use crate::rules::{
    RuleLookup, Segment, Stage, TraceStep, apply_rules, format_segments, union_segment_spans,
};
use crate::runekey::{RuneKey, rune_keys};
use crate::translit::ScriptTransliterator;
use crate::writer::{Rendering, WriteRequest, write as execute_write};

/// Embedded compiled `WURDARP\0` rule pack bytes included at build time.
pub const BUILTIN_RULE_PACK: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/builtin.wurda-rp"));

static BUILTIN_ALPHABET: OnceLock<Alphabet> = OnceLock::new();

/// Output of running input normalisation, segmentation, and phonology rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PhonologyRun {
    pub normalised_text: String,
    pub segments: Vec<Segment>,
    pub trace: Vec<TraceStep>,
    pub had_substitution: bool,
}

/// Immutable, thread-safe Alphabet engine loaded from a verified rule pack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alphabet {
    format_major: u16,
    format_minor: u16,
    content_version: String,
    payload: RulePackPayload,
    scripts: Vec<ScriptInfo>,
    pairings: Vec<PairingInfo>,
    phonology_normalisers: BTreeMap<String, PhonologyNormaliser>,
    transliterators: BTreeMap<String, ScriptTransliterator>,
}

impl Alphabet {
    /// Returns the compiled-in rule pack decoded once for the process.
    ///
    /// # Panics
    ///
    /// Panics only if the embedded rule pack bytes fail integrity or decode checks.
    /// `build.rs` decodes and verifies the embedded pack at compile time so this
    /// should never occur in normal builds.
    pub fn builtin() -> &'static Self {
        BUILTIN_ALPHABET.get_or_init(|| match Self::from_rule_pack(BUILTIN_RULE_PACK) {
            Ok(alphabet) => alphabet,
            Err(err) => panic!("built-in rule pack failed to decode: {err}"),
        })
    }

    /// Loads and verifies a rule pack from raw `WURDARP\0` bytes without disk I/O.
    pub fn from_rule_pack(bytes: &[u8]) -> Result<Self, AlphabetError> {
        let decoded = decode_rule_pack(bytes)?;
        let payload = decoded.payload;

        let phon_versions: BTreeMap<&str, &str> = crate::model::map_of(
            payload
                .phonology
                .iter()
                .map(|p| (p.id.as_str(), p.version.as_str())),
        );
        let ortho_versions: BTreeMap<&str, &str> = crate::model::map_of(
            payload
                .orthography
                .iter()
                .map(|o| (o.id.as_str(), o.version.as_str())),
        );
        let translit_versions: BTreeMap<&str, &str> = crate::model::map_of(
            payload
                .transliteration
                .iter()
                .map(|t| (t.id.as_str(), t.version.as_str())),
        );
        let basis_texts: BTreeMap<&str, &str> = crate::model::map_of(
            payload
                .bases
                .iter()
                .map(|b| (b.id.as_str(), b.text.as_str())),
        );

        let scripts = payload
            .scripts
            .iter()
            .map(|s| ScriptInfo {
                id: s.id.clone(),
                name: s.name.clone(),
                font_note: s.font_note.clone(),
                letters: s.letter.clone(),
                row_orders: s.row_orders.clone(),
                separators: s.separator.clone(),
            })
            .collect();

        let mut pairings = Vec::with_capacity(payload.pairings.len());
        for p in &payload.pairings {
            let phon_ver =
                phon_versions
                    .get(p.phonology.as_str())
                    .ok_or_else(|| AlphabetError::RulePack {
                        detail: format!("pairing '{}': missing phonology '{}'", p.id, p.phonology),
                    })?;
            let ortho_ver = ortho_versions.get(p.orthography.as_str()).ok_or_else(|| {
                AlphabetError::RulePack {
                    detail: format!(
                        "pairing '{}': missing orthography '{}'",
                        p.id, p.orthography
                    ),
                }
            })?;
            let translit_ver = translit_versions
                .get(p.transliteration.as_str())
                .ok_or_else(|| AlphabetError::RulePack {
                    detail: format!(
                        "pairing '{}': missing transliteration '{}'",
                        p.id, p.transliteration
                    ),
                })?;
            let basis_text = basis_texts.get(p.basis.text_id.as_str()).ok_or_else(|| {
                AlphabetError::RulePack {
                    detail: format!("pairing '{}': missing basis '{}'", p.id, p.basis.text_id),
                }
            })?;

            pairings.push(PairingInfo {
                id: p.id.clone(),
                phonology: ProfileRef {
                    id: p.phonology.clone(),
                    version: (*phon_ver).to_owned(),
                },
                orthography: ProfileRef {
                    id: p.orthography.clone(),
                    version: (*ortho_ver).to_owned(),
                },
                transliteration: ProfileRef {
                    id: p.transliteration.clone(),
                    version: (*translit_ver).to_owned(),
                },
                basis: Basis {
                    kind: p.basis.kind,
                    text_id: p.basis.text_id.clone(),
                    text: (*basis_text).to_owned(),
                },
                defaults: p.defaults,
            });
        }

        let scripts_by_id: BTreeMap<&str, &ScriptFile> =
            crate::model::map_of(payload.scripts.iter().map(|s| (s.id.as_str(), s)));

        let mut phonology_normalisers = BTreeMap::new();
        for phon in &payload.phonology {
            phonology_normalisers.insert(
                phon.id.clone(),
                PhonologyNormaliser::from_profile(&payload.sounds, phon)?,
            );
        }

        let mut transliterators = BTreeMap::new();
        for tr in &payload.transliteration {
            let script_file =
                scripts_by_id
                    .get(tr.script.as_str())
                    .ok_or_else(|| AlphabetError::RulePack {
                        detail: format!(
                            "transliteration '{}': unknown script '{}'",
                            tr.id, tr.script
                        ),
                    })?;
            transliterators.insert(
                tr.script.clone(),
                ScriptTransliterator::from_profile(script_file, tr)?,
            );
        }

        Ok(Self {
            format_major: decoded.format_major,
            format_minor: decoded.format_minor,
            content_version: decoded.content_version,
            payload,
            scripts,
            pairings,
            phonology_normalisers,
            transliterators,
        })
    }

    /// Returns the content version string of the loaded rule pack.
    pub fn rule_pack_version(&self) -> &str {
        &self.content_version
    }

    /// Returns the binary rule pack `(major, minor)` format version.
    pub const fn format_version(&self) -> (u16, u16) {
        (self.format_major, self.format_minor)
    }

    /// Lists all scripts in the loaded rule pack in deterministic order.
    pub fn scripts(&self) -> &[ScriptInfo] {
        &self.scripts
    }

    /// Lists all pairings in the loaded rule pack in deterministic order.
    pub fn pairings(&self) -> &[PairingInfo] {
        &self.pairings
    }

    /// Lists all sounds in the shared sound inventory.
    pub fn sounds(&self) -> &[SoundDef] {
        &self.payload.sounds
    }

    /// Lists all cited bibliographic and corpus sources.
    pub fn sources(&self) -> &[SourceDef] {
        &self.payload.sources
    }

    /// Lists all basis texts in the rule pack.
    pub fn bases(&self) -> &[BasisDef] {
        &self.payload.bases
    }

    /// Lists all phonology profiles in the rule pack.
    pub fn phonology_profiles(&self) -> &[PhonologyProfile] {
        &self.payload.phonology
    }

    /// Lists all orthography profiles in the rule pack.
    pub fn orthography_profiles(&self) -> &[OrthographyProfile] {
        &self.payload.orthography
    }

    /// Lists all transliteration profiles in the rule pack.
    pub fn transliteration_profiles(&self) -> &[TranslitProfile] {
        &self.payload.transliteration
    }

    /// Lists all cross-alphabet rune link definitions in the rule pack.
    pub fn all_rune_links(&self) -> &[RuneLinkDef] {
        &self.payload.rune_links
    }

    /// Returns all cross-alphabet links involving `letter_id` in both directions.
    pub fn rune_links(&self, letter_id: &str) -> Vec<ResolvedRuneLink> {
        let script_of = |id: &str| {
            self.scripts.iter().find_map(|s| {
                s.letters
                    .iter()
                    .any(|l| l.id == id)
                    .then_some(s.id.as_str())
            })
        };
        let mut out = Vec::new();
        for link in &self.payload.rune_links {
            if link.from == letter_id {
                if let Some(script_id) = script_of(&link.to) {
                    out.push(ResolvedRuneLink {
                        letter_id: link.to.clone(),
                        script_id: script_id.to_owned(),
                        kind: link.kind,
                        direction: RuneLinkDirection::Outgoing,
                        sources: link.sources.clone(),
                        note: link.note.clone(),
                    });
                }
            } else if link.to == letter_id
                && let Some(script_id) = script_of(&link.from)
            {
                out.push(ResolvedRuneLink {
                    letter_id: link.from.clone(),
                    script_id: script_id.to_owned(),
                    kind: link.kind,
                    direction: RuneLinkDirection::Incoming,
                    sources: link.sources.clone(),
                    note: link.note.clone(),
                });
            }
        }
        out
    }

    /// Returns the full decoded payload.
    pub const fn payload(&self) -> &RulePackPayload {
        &self.payload
    }

    /// Renders language notation into script runes, transliteration, glyphs, alternatives,
    /// trace steps, warnings, and basis metadata according to `req`.
    pub fn write(&self, req: &WriteRequest<'_>) -> Result<Rendering, AlphabetError> {
        execute_write(self, req)
    }

    /// Reads Unicode runes into transliteration, canonical rune keys, and ranked candidates.
    pub fn read(
        &self,
        req: &ReadRequest<'_>,
        lexicon: Option<&dyn Lexicon>,
    ) -> Result<Reading, AlphabetError> {
        execute_read(self, req, lexicon)
    }

    /// Computes canonical rune keys for `text` under `pairing` (main rendering plus alternatives).
    pub fn rune_keys(&self, pairing: &str, text: &str) -> Result<Vec<RuneKey>, AlphabetError> {
        rune_keys(self, pairing, text)
    }

    /// Returns the transliterator for `script`.
    pub(crate) fn transliterator(
        &self,
        script: &str,
    ) -> Result<&ScriptTransliterator, AlphabetError> {
        self.transliterators
            .get(script)
            .ok_or_else(|| AlphabetError::UnknownScript {
                id: script.to_owned(),
            })
    }

    /// Transliterates Unicode runes of `script` to standard Latin transliteration.
    ///
    /// Variant rune forms (such as double-bar `ᚻ`) map to the base letter's
    /// transliteration, and typed separator aliases (`:` and `·`) are preserved.
    /// Only ASCII space (`' '`) is permitted as whitespace; tabs, newlines, and
    /// non-breaking spaces return [`AlphabetError::UnknownCharacter`].
    pub fn transliterate(&self, script: &str, runes: &str) -> Result<String, AlphabetError> {
        let transliterator =
            self.transliterators
                .get(script)
                .ok_or_else(|| AlphabetError::UnknownScript {
                    id: script.to_owned(),
                })?;
        transliterator.transliterate(runes)
    }

    /// Strictly converts canonical Latin transliteration back into Unicode runes for `script`.
    ///
    /// This is the exact 1-to-1 inverse of [`Alphabet::transliterate`] for canonical runes and
    /// separators; it does not apply lenient input aliases such as `ng` or `R` (use
    /// [`Alphabet::from_transliteration_lenient`] for those).
    /// Only ASCII space (`' '`) is permitted as whitespace; tabs, newlines, and
    /// non-breaking spaces return [`AlphabetError::UnknownCharacter`].
    #[allow(clippy::wrong_self_convention)]
    pub fn from_transliteration(&self, script: &str, latin: &str) -> Result<String, AlphabetError> {
        let transliterator =
            self.transliterators
                .get(script)
                .ok_or_else(|| AlphabetError::UnknownScript {
                    id: script.to_owned(),
                })?;
        transliterator.decode_latin_strict(latin)
    }

    /// Leniently converts Latin transliteration (including accepted scholarly aliases such as
    /// `ng` -> `ᛜ` and `R` -> `ᛉ`) back into Unicode runes for `script`.
    ///
    /// Only ASCII space (`' '`) is permitted as whitespace; tabs, newlines, and
    /// non-breaking spaces return [`AlphabetError::UnknownCharacter`].
    #[allow(clippy::wrong_self_convention)]
    pub fn from_transliteration_lenient(
        &self,
        script: &str,
        latin: &str,
    ) -> Result<String, AlphabetError> {
        let transliterator =
            self.transliterators
                .get(script)
                .ok_or_else(|| AlphabetError::UnknownScript {
                    id: script.to_owned(),
                })?;
        transliterator.decode_latin_lenient(latin)
    }

    /// Splits `text` into phonological sounds and boundaries using `phonology_id`.
    ///
    /// Runs input normalisation, longest-match segmentation, and the profile's
    /// phonology rules without executing any script orthography stage.
    /// When `trace` is `true`, normalisation, segmentation, and phonology rule steps
    /// are recorded in [`SegmentedPhonology::trace`].
    pub fn segment(
        &self,
        phonology_id: &str,
        text: &str,
        trace: bool,
    ) -> Result<SegmentedPhonology, AlphabetError> {
        if !self.payload.phonology.iter().any(|p| p.id == phonology_id) {
            return Err(AlphabetError::UnknownPhonology {
                id: phonology_id.to_owned(),
            });
        }
        let run = self.run_phonology(phonology_id, text, trace)?;
        let mut units = Vec::with_capacity(run.segments.len());
        for seg in run.segments {
            let kind = match seg.kind {
                crate::rules::SegmentKind::Sound {
                    id,
                    class,
                    features,
                } => PhonologyUnitKind::Sound {
                    id,
                    class,
                    features,
                },
                crate::rules::SegmentKind::Boundary(b) => PhonologyUnitKind::Boundary(b),
                crate::rules::SegmentKind::Letter { .. }
                | crate::rules::SegmentKind::Separator(_) => {
                    return Err(AlphabetError::RulePack {
                        detail: format!(
                            "phonology '{phonology_id}' emitted non-phonological segment"
                        ),
                    });
                }
            };
            units.push(PhonologyUnit {
                kind,
                span: seg.span,
            });
        }
        Ok(SegmentedPhonology {
            normalised_text: run.normalised_text,
            units,
            trace: run.trace,
            had_substitution: run.had_substitution,
        })
    }

    /// Normalises caller text and segments it into sound/boundary units using `phonology_id`.
    pub(crate) fn normalise_and_segment(
        &self,
        phonology_id: &str,
        text: &str,
    ) -> Result<SegmentedInput, AlphabetError> {
        let normaliser = self
            .phonology_normalisers
            .get(phonology_id)
            .ok_or_else(|| AlphabetError::RulePack {
                detail: format!("unknown phonology profile '{phonology_id}'"),
            })?;
        normaliser.normalise_and_segment(text)
    }

    /// Runs normalisation, segmentation, and ordered phonology rules for `phonology_id`.
    pub(crate) fn run_phonology(
        &self,
        phonology_id: &str,
        text: &str,
        record_trace: bool,
    ) -> Result<PhonologyRun, AlphabetError> {
        let profile = self
            .payload
            .phonology
            .iter()
            .find(|p| p.id == phonology_id)
            .ok_or_else(|| AlphabetError::RulePack {
                detail: format!("unknown phonology profile '{phonology_id}'"),
            })?;
        let segmented = self.normalise_and_segment(phonology_id, text)?;
        let lookup = RuleLookup::phonology_only(&self.payload.sounds);
        let segment_trace = record_trace.then(|| TraceStep {
            stage: Stage::Segment,
            rule: "segment".to_owned(),
            note: format!("sounds from {}", segmented.normalised_text),
            before: segmented.normalised_text.clone(),
            after: format_segments(&segmented.segments, &lookup),
            span: union_segment_spans(&segmented.segments),
        });
        let (segments, rule_trace) = apply_rules(
            &profile.rule,
            segmented.segments,
            &lookup,
            &BTreeSet::new(),
            record_trace,
        )?;

        let mut trace = Vec::new();
        if record_trace {
            for step in segmented.trace {
                trace.push(TraceStep {
                    stage: Stage::Normalise,
                    rule: step.rule,
                    note: step.note,
                    before: step.before,
                    after: step.after,
                    span: step.span,
                });
            }
            if let Some(step) = segment_trace {
                trace.push(step);
            }
            trace.extend(rule_trace);
        }

        Ok(PhonologyRun {
            normalised_text: segmented.normalised_text,
            segments,
            trace,
            had_substitution: segmented.had_substitution,
        })
    }
}
