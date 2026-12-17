//! Canonical data models for scripts, profiles, rules, pairings, and rule packs.
//!
//! All types in this module avoid `#[serde(untagged)]` so `postcard` binary
//! serialization and deserialization remain deterministic and lossless.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Expected file format version for v0.1 TOML data files.
pub const DATA_FORMAT_VERSION: u32 = 1;

/// Broad articulatory class of a sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoundClass {
    Vowel,
    Consonant,
}

/// Vowel height feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VowelHeight {
    High,
    Mid,
    Low,
}

/// Vowel backness feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VowelBackness {
    Front,
    Central,
    Back,
}

/// Binary phonological feature value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum YesNo {
    Yes,
    No,
}

/// Segment length feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SegmentLength {
    Short,
    Long,
    Overlong,
}

/// Consonant place of articulation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    Labial,
    Dental,
    Alveolar,
    Palatal,
    Velar,
    Labiovelar,
}

/// Consonant manner of articulation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Manner {
    Stop,
    Fricative,
    Nasal,
    Lateral,
    Rhotic,
    Approximant,
}

/// Boundary segment type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Boundary {
    #[serde(rename = "#")]
    Word,
    #[serde(rename = "+")]
    Element,
}

/// Feature bundle attached to a sound or applied by a `set` rule action.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FeatureSet {
    pub height: Option<VowelHeight>,
    pub backness: Option<VowelBackness>,
    pub round: Option<YesNo>,
    pub length: Option<SegmentLength>,
    pub nasal: Option<YesNo>,
    pub place: Option<Place>,
    pub manner: Option<Manner>,
    pub voice: Option<YesNo>,
}

/// Bibliographic or corpus source entry from `sources.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceDef {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub authors: Vec<String>,
    pub year: Option<u16>,
    pub publisher: Option<String>,
    pub doi: Option<String>,
    pub url: Option<String>,
    pub reference: String,
    pub note: Option<String>,
}

/// Parsed `sources.toml` file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourcesFile {
    pub format_version: u32,
    pub source: Vec<SourceDef>,
}

/// Basis text entry from `basis.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BasisDef {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub sources: Vec<String>,
}

/// Parsed `basis.toml` file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BasisFile {
    pub format_version: u32,
    pub basis: Vec<BasisDef>,
}

/// Sound inventory entry from `sounds.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SoundDef {
    pub id: String,
    pub ipa: String,
    pub class: SoundClass,
    pub height: Option<VowelHeight>,
    pub backness: Option<VowelBackness>,
    pub round: Option<YesNo>,
    pub length: Option<SegmentLength>,
    pub nasal: Option<YesNo>,
    pub place: Option<Place>,
    pub manner: Option<Manner>,
    pub voice: Option<YesNo>,
    pub note: Option<String>,
}

/// Parsed `sounds.toml` file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SoundsFile {
    pub format_version: u32,
    pub sound: Vec<SoundDef>,
}

/// Separator character defined on a script.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptSeparatorDef {
    pub id: String,
    pub char: String,
    pub name: Option<String>,
}

/// Historical or reconstructed name for a script letter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LetterNameDef {
    pub name: String,
    pub language: String,
    pub source: String,
    #[serde(default)]
    pub uncertain: bool,
}

/// Variant glyph shape of a script letter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LetterVariantDef {
    pub id: String,
    pub char: Option<String>,
    pub note: Option<String>,
    pub description: Option<String>,
    pub region: Option<String>,
    pub period: Option<String>,
    pub source: Option<String>,
}

/// Letter entry inside a `scripts/*.toml` file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LetterDef {
    pub id: String,
    pub char: Option<String>,
    pub translit: String,
    #[serde(default)]
    pub accepted_translit: Vec<String>,
    pub sounds: Vec<String>,
    #[serde(default)]
    pub disputed: bool,
    pub aett: Option<u8>,
    pub first_attested: Option<i32>,
    pub names: Vec<LetterNameDef>,
    #[serde(default)]
    pub variants: Vec<LetterVariantDef>,
}

/// Parsed `scripts/*.toml` file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptFile {
    pub format_version: u32,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub row_orders: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub separator: Vec<ScriptSeparatorDef>,
    pub letter: Vec<LetterDef>,
}

/// Unicode normalisation mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnicodeNorm {
    #[default]
    Nfc,
}

/// Pre-segmentation substitution entry in a phonology profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubstitutionRule {
    pub from: String,
    pub to: String,
    pub only_if_absent: Option<String>,
    #[serde(default)]
    pub between_elements: bool,
    pub note: Option<String>,
}

/// Normalisation configuration in a phonology profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NormaliseConfig {
    #[serde(default)]
    pub unicode: UnicodeNorm,
    #[serde(default = "default_true")]
    pub lowercase: bool,
    #[serde(default = "default_true")]
    pub strip_leading_asterisk: bool,
    #[serde(default)]
    pub substitutions: Vec<SubstitutionRule>,
}

const fn default_true() -> bool {
    true
}

/// Longest-match segmentation rule in a phonology profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SegmentMapping {
    pub notation: String,
    pub sound: String,
    pub features: Option<FeatureSet>,
}

/// Stage in which a rule executes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleStage {
    Phonology,
    Feature,
    Cluster,
    Letter,
    Separator,
}

/// Activation mode of a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleMode {
    Always,
    Default,
    Variant,
}

/// Epistemic status of a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleStatus {
    Attested,
    Convention,
}

/// Word separator option.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Separator {
    None,
    Space,
    SingleDot,
    DoubleDot,
    Cross,
}

/// Writing direction hint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Ltr,
    Rtl,
    Boustrophedon,
}

/// Replacement payload for `replace`, `insert_before`, and `insert_after` actions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SegmentReplacement {
    Sounds(Vec<String>),
    Letters(Vec<String>),
    Separator(Separator),
    FromLetterTable(bool),
}

/// Action executed when a rule matches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleAction {
    Delete,
    Set(FeatureSet),
    Replace(SegmentReplacement),
    InsertBefore(SegmentReplacement),
    InsertAfter(SegmentReplacement),
}

/// Canonical segment pattern matcher stored in compiled rule packs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SegmentPattern {
    Boundary(Boundary),
    Spec(Box<SegmentPatternSpec>),
}

/// Structured segment constraints in a canonical pattern matcher.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SegmentPatternSpec {
    pub sound: Vec<String>,
    pub letter: Vec<String>,
    pub boundary: Vec<Boundary>,
    pub class: Vec<SoundClass>,
    pub height: Vec<VowelHeight>,
    pub backness: Vec<VowelBackness>,
    pub round: Vec<YesNo>,
    pub length: Vec<SegmentLength>,
    pub nasal: Vec<YesNo>,
    pub place: Vec<Place>,
    pub manner: Vec<Manner>,
    pub voice: Vec<YesNo>,
    pub same_as: Option<u8>,
    pub any_of: Vec<SegmentPattern>,
}

/// Explicit reader expansion when a rule is not mechanically invertible.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadExpansion {
    pub sounds: Vec<String>,
    pub note: Option<String>,
}

/// Canonical compiled rule shared by phonology and orthography profiles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleDef {
    pub id: String,
    pub stage: RuleStage,
    pub note: String,
    pub r#match: Vec<SegmentPattern>,
    pub left: Vec<SegmentPattern>,
    pub right: Vec<SegmentPattern>,
    pub action: RuleAction,
    pub mode: RuleMode,
    pub status: RuleStatus,
    pub sources: Vec<String>,
    pub examples: Vec<String>,
    pub since: Option<String>,
    pub read: Vec<ReadExpansion>,
}

/// Compiled phonology profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhonologyProfile {
    pub format_version: u32,
    pub id: String,
    pub version: String,
    pub language: String,
    pub notation: String,
    pub sources: Vec<String>,
    pub normalise: NormaliseConfig,
    pub segment: Vec<SegmentMapping>,
    pub rule: Vec<RuleDef>,
}

/// Inclusive historical date range for an orthography profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeriodRange {
    pub from: i32,
    pub to: i32,
}

/// Compiled orthography profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrthographyProfile {
    pub format_version: u32,
    pub id: String,
    pub version: String,
    pub script: String,
    pub period: PeriodRange,
    pub sources: Vec<String>,
    pub rule: Vec<RuleDef>,
}

/// Letter transliteration mapping in `translit/*.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslitMapping {
    pub letter: String,
    pub output: String,
    #[serde(default)]
    pub accepted: Vec<String>,
}

/// Separator transliteration mapping in `translit/*.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslitSeparator {
    pub char: String,
    pub output: String,
    #[serde(default)]
    pub accepted: Vec<String>,
}

/// Compiled transliteration profile from `translit/*.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslitProfile {
    pub format_version: u32,
    pub id: String,
    pub version: String,
    pub script: String,
    pub mapping: Vec<TranslitMapping>,
    #[serde(default)]
    pub separator: Vec<TranslitSeparator>,
}

/// Kind of evidence behind a pairing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BasisKind {
    Convention,
    Inscriptions,
}

/// Basis reference in `pairings.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingBasisDef {
    pub kind: BasisKind,
    pub text_id: String,
}

/// Default rendering options in `pairings.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingDefaults {
    pub separator: Separator,
    pub direction: Direction,
    pub max_alternatives: u8,
}

/// Pairing entry from `pairings.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingDef {
    pub id: String,
    pub phonology: String,
    pub orthography: String,
    pub transliteration: String,
    pub basis: PairingBasisDef,
    pub defaults: PairingDefaults,
}

/// Parsed `pairings.toml` file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingsFile {
    pub format_version: u32,
    pub pairing: Vec<PairingDef>,
}

/// Full compiled rule pack payload encoded with `postcard`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RulePackPayload {
    pub sounds: Vec<SoundDef>,
    pub sources: Vec<SourceDef>,
    pub bases: Vec<BasisDef>,
    pub scripts: Vec<ScriptFile>,
    pub phonology: Vec<PhonologyProfile>,
    pub orthography: Vec<OrthographyProfile>,
    pub transliteration: Vec<TranslitProfile>,
    pub pairings: Vec<PairingDef>,
}

/// Public script summary returned by `Alphabet::scripts`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptInfo {
    pub id: String,
    pub name: String,
    pub letters: Vec<LetterDef>,
    pub row_orders: BTreeMap<String, Vec<String>>,
    pub separators: Vec<ScriptSeparatorDef>,
}

/// Profile ID and semantic version pair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileRef {
    pub id: String,
    pub version: String,
}

/// Resolved basis attached to a pairing or rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Basis {
    pub kind: BasisKind,
    pub text_id: String,
    pub text: String,
}

/// Public pairing summary returned by `Alphabet::pairings`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairingInfo {
    pub id: String,
    pub phonology: ProfileRef,
    pub orthography: ProfileRef,
    pub transliteration: ProfileRef,
    pub basis: Basis,
    pub defaults: PairingDefaults,
}
