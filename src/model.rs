//! Canonical data models for scripts, profiles, rules, pairings, and rule packs.
//!
//! All types in this module avoid `#[serde(untagged)]` and unbounded recursion
//! so `postcard` binary serialization and deserialization remain deterministic,
//! bounded in stack depth, and lossless.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Expected file format version for v0.1 TOML data files.
pub const DATA_FORMAT_VERSION: u32 = 1;

/// Builds a map one entry at a time. `collect` sorts first, and the compiler writes a whole sort
/// for every kind of iterator, which made up a large part of the WebAssembly build.
pub(crate) fn map_of<K: Ord, V>(entries: impl Iterator<Item = (K, V)>) -> BTreeMap<K, V> {
    let mut map = BTreeMap::new();
    for (key, value) in entries {
        map.insert(key, value);
    }
    map
}

/// Broad articulatory class of a sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoundClass {
    /// Vowel segment.
    Vowel,
    /// Consonant segment.
    Consonant,
}

/// Vowel height feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VowelHeight {
    /// High vowel.
    High,
    /// Mid vowel.
    Mid,
    /// Low vowel.
    Low,
}

/// Vowel backness feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VowelBackness {
    /// Front vowel.
    Front,
    /// Central vowel.
    Central,
    /// Back vowel.
    Back,
}

/// Binary phonological feature value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum YesNo {
    /// Feature is present.
    Yes,
    /// Feature is absent.
    No,
}

/// Segment length feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SegmentLength {
    /// Short vowel or singleton consonant.
    Short,
    /// Long vowel or geminate consonant.
    Long,
    /// Overlong (trimoric) vowel.
    Overlong,
}

/// Consonant place of articulation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    /// Labial articulation.
    Labial,
    /// Dental articulation.
    Dental,
    /// Alveolar articulation.
    Alveolar,
    /// Palatal articulation.
    Palatal,
    /// Velar articulation.
    Velar,
    /// Labiovelar articulation.
    Labiovelar,
}

/// Consonant manner of articulation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Manner {
    /// Oral stop (plosive).
    Stop,
    /// Fricative.
    Fricative,
    /// Nasal stop.
    Nasal,
    /// Lateral approximant.
    Lateral,
    /// Rhotic consonant.
    Rhotic,
    /// Central approximant or glide.
    Approximant,
}

/// Boundary segment type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Boundary {
    /// Word boundary (`#`).
    #[serde(rename = "#")]
    Word,
    /// Compound element boundary (`+`).
    #[serde(rename = "+")]
    Element,
}

/// Feature bundle attached to a sound or applied by a `set` rule action.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FeatureSet {
    /// Vowel height.
    pub height: Option<VowelHeight>,
    /// Vowel backness.
    pub backness: Option<VowelBackness>,
    /// Vowel lip rounding.
    pub round: Option<YesNo>,
    /// Segment length.
    pub length: Option<SegmentLength>,
    /// Vowel nasality.
    pub nasal: Option<YesNo>,
    /// Consonant place of articulation.
    pub place: Option<Place>,
    /// Consonant manner of articulation.
    pub manner: Option<Manner>,
    /// Consonant voicing.
    pub voice: Option<YesNo>,
}

/// Parsed `pack.toml` metadata file controlling the built-in pack content version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackMetadataFile {
    /// File format version (must be 1).
    pub format_version: u32,
    /// Date-plus-counter content version (such as `2026.12.1`).
    pub content_version: String,
}

/// Bibliographic or corpus source entry from `sources.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceDef {
    /// Stable source key cited by letters and rules.
    pub id: String,
    /// Publication or corpus title.
    pub title: String,
    /// Optional author list.
    #[serde(default)]
    pub authors: Vec<String>,
    /// Optional publication year.
    pub year: Option<u16>,
    /// Optional publisher name.
    pub publisher: Option<String>,
    /// Optional DOI string.
    pub doi: Option<String>,
    /// Optional reference URL.
    pub url: Option<String>,
    /// Full formatted citation reference.
    pub reference: String,
    /// Optional explanatory note.
    pub note: Option<String>,
}

/// Parsed `sources.toml` file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourcesFile {
    /// File format version (must be 1).
    pub format_version: u32,
    /// Source entries.
    pub source: Vec<SourceDef>,
}

/// Basis text entry from `basis.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BasisDef {
    /// Basis entry identifier referenced by pairings.
    pub id: String,
    /// English explanation returned with renderings.
    pub text: String,
    /// Optional cited source keys.
    #[serde(default)]
    pub sources: Vec<String>,
}

/// Parsed `basis.toml` file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BasisFile {
    /// File format version (must be 1).
    pub format_version: u32,
    /// Basis entries.
    pub basis: Vec<BasisDef>,
}

/// Sound inventory entry from `sounds.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SoundDef {
    /// Stable sound identifier.
    pub id: String,
    /// IPA symbol for the sound.
    pub ipa: String,
    /// Broad class (`vowel` or `consonant`).
    pub class: SoundClass,
    /// Vowel height (required for vowels).
    pub height: Option<VowelHeight>,
    /// Vowel backness (required for vowels).
    pub backness: Option<VowelBackness>,
    /// Vowel lip rounding (required for vowels).
    pub round: Option<YesNo>,
    /// Default segment length.
    pub length: Option<SegmentLength>,
    /// Vowel nasality.
    pub nasal: Option<YesNo>,
    /// Consonant place of articulation (required for consonants).
    pub place: Option<Place>,
    /// Consonant manner of articulation (required for consonants).
    pub manner: Option<Manner>,
    /// Consonant voicing (required for consonants).
    pub voice: Option<YesNo>,
    /// Optional note describing notation or context.
    pub note: Option<String>,
    /// Optional source keys backing feature assignments.
    #[serde(default)]
    pub sources: Vec<String>,
}

/// Parsed `sounds.toml` file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SoundsFile {
    /// File format version (must be 1).
    pub format_version: u32,
    /// Sound entries.
    pub sound: Vec<SoundDef>,
}

/// Separator character defined on a script.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptSeparatorDef {
    /// Stable separator identifier (for example `single-dot`).
    pub id: String,
    /// Single Unicode separator character.
    pub char: String,
    /// Optional human-readable Unicode character name.
    pub name: Option<String>,
}

/// Historical or reconstructed name for a script letter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LetterNameDef {
    /// Reconstructed or attested letter name.
    pub name: String,
    /// Language tag (such as `gem-pro`).
    pub language: String,
    /// Cited source key.
    pub source: String,
    /// Whether the reconstructed name is uncertain.
    #[serde(default)]
    pub uncertain: bool,
    /// Whether this entry is a modern label or description rather than a historical rune name.
    #[serde(default)]
    pub description: bool,
}

/// Variant glyph shape of a script letter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LetterVariantDef {
    /// Stable variant identifier.
    pub id: String,
    /// Optional Unicode character if encoded separately.
    pub char: Option<String>,
    /// Optional short note.
    pub note: Option<String>,
    /// Optional detailed shape description.
    pub description: Option<String>,
    /// Optional geographical region.
    pub region: Option<String>,
    /// Optional period description.
    pub period: Option<String>,
    /// Cited source key.
    pub source: String,
}

/// Letter entry inside a `scripts/*.toml` file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LetterDef {
    /// Stable letter identifier (for example `elder.hagalaz`).
    pub id: String,
    /// Primary Unicode character if one exists.
    pub char: Option<String>,
    /// Standard Latin transliteration.
    pub translit: String,
    /// Additional accepted Latin transliterations.
    #[serde(default)]
    pub accepted_translit: Vec<String>,
    /// Sound IDs represented by this letter.
    pub sounds: Vec<String>,
    /// Whether the letter's sound value is disputed.
    #[serde(default)]
    pub disputed: bool,
    /// Optional ætt or group index.
    pub aett: Option<u8>,
    /// Optional numeric value of the letter (for example 1 to 900 in the Gothic alphabet).
    #[serde(default)]
    pub number: Option<u16>,
    /// Optional approximate earliest attestation year.
    pub first_attested: Option<i32>,
    /// Known or reconstructed letter names with sources.
    pub names: Vec<LetterNameDef>,
    /// Cited source keys backing the letter's code point, transliteration, ætt, sounds, and attestation.
    pub sources: Vec<String>,
    /// Variant glyph shapes.
    #[serde(default)]
    pub variants: Vec<LetterVariantDef>,
}

/// Parsed `scripts/*.toml` file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptFile {
    /// File format version (must be 1).
    pub format_version: u32,
    /// Stable script identifier.
    pub id: String,
    /// Display name of the script.
    pub name: String,
    /// Optional font requirement note (for variants that share Unicode code points).
    #[serde(default)]
    pub font_note: Option<String>,
    /// Named letter sequences representing historical row orders.
    #[serde(default)]
    pub row_orders: BTreeMap<String, Vec<String>>,
    /// Word dividers defined for the script.
    #[serde(default)]
    pub separator: Vec<ScriptSeparatorDef>,
    /// Letters belonging to the script.
    pub letter: Vec<LetterDef>,
}

/// Unicode normalisation mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnicodeNorm {
    /// Canonical decomposition followed by canonical composition (NFC).
    #[default]
    Nfc,
}

/// Pre-segmentation substitution entry in a phonology profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubstitutionRule {
    /// Substring to replace.
    pub from: String,
    /// Replacement substring.
    pub to: String,
    /// Apply only if the input does not already contain this substring.
    pub only_if_absent: Option<String>,
    /// Apply only when occurring between compound elements.
    #[serde(default)]
    pub between_elements: bool,
    /// Whether this substitution is marked *proposed* in the spec.
    #[serde(default)]
    pub proposed: bool,
    /// Optional cited source keys backing this substitution.
    #[serde(default)]
    pub sources: Vec<String>,
    /// Optional explanatory note.
    pub note: Option<String>,
}

/// Normalisation configuration in a phonology profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NormaliseConfig {
    /// Unicode normalisation form applied before substitutions.
    #[serde(default)]
    pub unicode: UnicodeNorm,
    /// Whether to fold input text to lowercase.
    #[serde(default = "default_true")]
    pub lowercase: bool,
    /// Whether to remove a leading reconstruction asterisk (`*`).
    #[serde(default = "default_true")]
    pub strip_leading_asterisk: bool,
    /// Ordered input substitutions logged in the trace.
    #[serde(default)]
    pub substitutions: Vec<SubstitutionRule>,
}

const fn default_true() -> bool {
    true
}

/// Longest-match segmentation rule in a phonology profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SegmentMapping {
    /// Input notation sequence (in NFC).
    pub notation: String,
    /// Target sound ID or boundary (`#`, `+`).
    pub sound: String,
    /// Features attached to the segmented sound.
    pub features: Option<FeatureSet>,
    /// Whether this segment mapping is marked *proposed* pending expert sign-off.
    #[serde(default)]
    pub proposed: bool,
    /// Optional cited source keys backing this segment mapping.
    #[serde(default)]
    pub sources: Vec<String>,
}

/// Stage in which a rule executes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleStage {
    /// Phonological assimilation or gemination stage.
    Phonology,
    /// Orthographic feature adjustment stage.
    Feature,
    /// Orthographic cluster stage.
    Cluster,
    /// Orthographic letter table stage.
    Letter,
    /// Orthographic separator stage.
    Separator,
}

/// Activation mode of a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleMode {
    /// Always runs in main rendering and alternatives.
    Always,
    /// Runs in main rendering; toggled off when exploring alternatives.
    Default,
    /// Off in main rendering; toggled on when exploring alternatives.
    Variant,
}

/// Epistemic status of a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleStatus {
    /// Attested in historical inscriptions.
    Attested,
    /// Modern editorial convention where inscriptions give no answer.
    Convention,
    /// Draft rule awaiting confirmation against inscriptions or handbooks.
    ToConfirm,
}

/// Expert review state of a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleCheck {
    /// Awaiting expert review.
    Pending,
    /// Reviewed and confirmed by a runologist or historical linguist.
    Confirmed,
}

/// Word separator option.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Separator {
    /// No divider between words.
    None,
    /// ASCII space between words.
    Space,
    /// Runic single dot (`᛫`, U+16EB).
    SingleDot,
    /// Runic double dot (`᛬`, U+16EC).
    DoubleDot,
    /// Runic cross (`᛭`, U+16ED).
    Cross,
}

/// Writing direction hint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// Left to right.
    Ltr,
    /// Right to left.
    Rtl,
    /// Alternating line direction (boustrophedon).
    Boustrophedon,
}

/// Replacement payload for `replace`, `insert_before`, and `insert_after` actions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SegmentReplacement {
    /// Replace or insert sound IDs.
    Sounds(Vec<String>),
    /// Replace or insert script letter IDs.
    Letters(Vec<String>),
    /// Replace or insert a word separator.
    Separator(Separator),
    /// Map each matched sound via the script's letter table.
    FromLetterTable(bool),
}

/// Action executed when a rule matches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleAction {
    /// Delete the matched segment(s).
    Delete,
    /// Mutate phonological features on the matched segment(s).
    Set(FeatureSet),
    /// Merge matched segments into one segment, keeping `match[0]`'s sound identity,
    /// discarding the remaining matched segments' features, applying feature overrides,
    /// and taking the union span across all matched segments.
    Merge(FeatureSet),
    /// Replace the matched segment(s).
    Replace(SegmentReplacement),
    /// Insert segment(s) before the match.
    InsertBefore(SegmentReplacement),
    /// Insert segment(s) after the match.
    InsertAfter(SegmentReplacement),
}

/// Canonical segment pattern matcher stored in compiled rule packs.
///
/// `any_of` holds `FlatSegmentPattern` values so pattern depth is statically bounded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SegmentPattern {
    /// Match a word or element boundary.
    Boundary(Boundary),
    /// Match segment properties or a flat list of alternatives.
    Spec(Box<SegmentPatternSpec>),
}

/// Flat segment pattern inside `any_of` (no nested `any_of` allowed).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FlatSegmentPattern {
    /// Match a word or element boundary.
    Boundary(Boundary),
    /// Match segment properties without further nesting.
    Spec(Box<FlatSegmentPatternSpec>),
}

/// Shared flat segment constraint fields.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FlatSegmentPatternSpec {
    /// Allowed sound IDs.
    pub sound: Vec<String>,
    /// Allowed letter IDs.
    pub letter: Vec<String>,
    /// Allowed boundary types.
    pub boundary: Vec<Boundary>,
    /// Allowed sound classes.
    pub class: Vec<SoundClass>,
    /// Allowed vowel heights.
    pub height: Vec<VowelHeight>,
    /// Allowed vowel backnesses.
    pub backness: Vec<VowelBackness>,
    /// Allowed rounding values.
    pub round: Vec<YesNo>,
    /// Allowed lengths.
    pub length: Vec<SegmentLength>,
    /// Allowed nasality values.
    pub nasal: Vec<YesNo>,
    /// Allowed places of articulation.
    pub place: Vec<Place>,
    /// Allowed manners of articulation.
    pub manner: Vec<Manner>,
    /// Allowed voicing values.
    pub voice: Vec<YesNo>,
    /// Require equality with the segment at the given 0-based `match` index.
    pub same_as: Option<u8>,
}

/// Top-level structured segment constraints in a canonical pattern matcher.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SegmentPatternSpec {
    /// Allowed sound IDs.
    pub sound: Vec<String>,
    /// Allowed letter IDs.
    pub letter: Vec<String>,
    /// Allowed boundary types.
    pub boundary: Vec<Boundary>,
    /// Allowed sound classes.
    pub class: Vec<SoundClass>,
    /// Allowed vowel heights.
    pub height: Vec<VowelHeight>,
    /// Allowed vowel backnesses.
    pub backness: Vec<VowelBackness>,
    /// Allowed rounding values.
    pub round: Vec<YesNo>,
    /// Allowed lengths.
    pub length: Vec<SegmentLength>,
    /// Allowed nasality values.
    pub nasal: Vec<YesNo>,
    /// Allowed places of articulation.
    pub place: Vec<Place>,
    /// Allowed manners of articulation.
    pub manner: Vec<Manner>,
    /// Allowed voicing values.
    pub voice: Vec<YesNo>,
    /// Require equality with the segment at the given 0-based `match` index.
    pub same_as: Option<u8>,
    /// Flat disjunction of alternative patterns.
    pub any_of: Vec<FlatSegmentPattern>,
}

/// Explicit reader expansion when a rule is not mechanically invertible.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadExpansion {
    /// Candidate sound sequence produced during reading.
    pub sounds: Vec<String>,
    /// Optional explanatory note.
    pub note: Option<String>,
}

/// Canonical compiled rule shared by phonology and orthography profiles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleDef {
    /// Stable rule identifier.
    pub id: String,
    /// Execution stage.
    pub stage: RuleStage,
    /// Plain-English description logged in traces.
    pub note: String,
    /// Optional non-fatal warning emitted when this rule fires in the main rendering.
    #[serde(default)]
    pub warning: Option<String>,
    /// Target segment sequence (1 to 4 patterns).
    pub r#match: Vec<SegmentPattern>,
    /// Optional left context patterns (0 to 4).
    pub left: Vec<SegmentPattern>,
    /// Optional right context patterns (0 to 4).
    pub right: Vec<SegmentPattern>,
    /// Action performed when the rule matches.
    pub action: RuleAction,
    /// Activation mode (`always`, `default`, or `variant`).
    pub mode: RuleMode,
    /// Optional `default` rule identifier replaced when this `variant` rule is enabled.
    #[serde(default)]
    pub replaces: Option<String>,
    /// Optional sound identifiers; when present anywhere in a word, this rule is skipped for that word.
    #[serde(default)]
    pub skip_if_word_has: Vec<String>,
    /// Epistemic status (`attested`, `convention`, or `to_confirm`).
    pub status: RuleStatus,
    /// Optional qualifier on `status` (for example `"from about 400"`).
    pub status_note: Option<String>,
    /// Expert check state (`pending` or `confirmed`).
    pub check: RuleCheck,
    /// Cited source keys.
    pub sources: Vec<String>,
    /// Optional corpus or handbook examples.
    pub examples: Vec<String>,
    /// Optional profile version in which the rule arrived.
    pub since: Option<String>,
    /// Explicit reader expansions if not mechanically invertible.
    pub read: Vec<ReadExpansion>,
}

/// Compiled phonology profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhonologyProfile {
    /// File format version (must be 1).
    pub format_version: u32,
    /// Stable profile identifier.
    pub id: String,
    /// Semantic version string (`major.minor.patch`).
    pub version: String,
    /// Language tag (such as `gem-pro`).
    pub language: String,
    /// Input notation identifier (such as `wiktionary`).
    pub notation: String,
    /// Optional cited source keys.
    pub sources: Vec<String>,
    /// Normalisation configuration.
    pub normalise: NormaliseConfig,
    /// Longest-match notation-to-sound mappings.
    pub segment: Vec<SegmentMapping>,
    /// Ordered phonological rules.
    pub rule: Vec<RuleDef>,
}

/// Inclusive historical date range for an orthography profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeriodRange {
    /// Start year (inclusive, negative for BCE).
    pub from: i32,
    /// End year (inclusive).
    pub to: i32,
    /// Whether the period bounds are marked *proposed* in the spec.
    #[serde(default)]
    pub proposed: bool,
}

/// Non-rewriting writing-direction specification in `orthography/*.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrthographyDirection {
    /// Rule identifier in the specification table (for example `"eld.direction"`).
    pub id: String,
    /// Default writing direction hint.
    pub default: Direction,
    /// Writing directions supported on request.
    pub supported: Vec<Direction>,
    /// Rule mode in the specification table.
    pub mode: RuleMode,
    /// Scholarly certainty status.
    pub status: RuleStatus,
    /// Optional status caveat or attestation detail.
    #[serde(default)]
    pub status_note: Option<String>,
    /// Expert verification state (`pending` until reviewed).
    pub check: RuleCheck,
    /// Plain-English explanation.
    pub note: String,
    /// Optional cited source keys.
    #[serde(default)]
    pub sources: Vec<String>,
}

/// Compiled orthography profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrthographyProfile {
    /// File format version (must be 1).
    pub format_version: u32,
    /// Stable profile identifier.
    pub id: String,
    /// Optional shared rune-key namespace across variants (defaults to `id`).
    #[serde(default)]
    pub key_family: Option<String>,
    /// Semantic version string (`major.minor.patch`).
    pub version: String,
    /// Target script identifier.
    pub script: String,
    /// Historical date range covered by the profile.
    pub period: PeriodRange,
    /// Optional cited source keys.
    pub sources: Vec<String>,
    /// Optional non-rewriting writing-direction rule metadata (`eld.direction`).
    #[serde(default)]
    pub direction: Option<OrthographyDirection>,
    /// Ordered orthographic rules.
    pub rule: Vec<RuleDef>,
}

impl OrthographyProfile {
    /// Returns the rune-key namespace for this profile (`key_family` if set, otherwise `id`).
    pub fn key_namespace(&self) -> &str {
        self.key_family.as_deref().unwrap_or(&self.id)
    }
}

/// Letter transliteration mapping in `translit/*.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslitMapping {
    /// Target script letter identifier.
    pub letter: String,
    /// Canonical Latin transliteration output.
    pub output: String,
    /// Additional accepted Latin input forms.
    #[serde(default)]
    pub accepted: Vec<String>,
}

/// Separator transliteration mapping in `translit/*.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslitSeparator {
    /// Single Unicode separator character in the script.
    pub char: String,
    /// Canonical Latin separator output.
    pub output: String,
    /// Additional accepted Latin separator inputs.
    #[serde(default)]
    pub accepted: Vec<String>,
}

/// Compiled transliteration profile from `translit/*.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslitProfile {
    /// File format version (must be 1).
    pub format_version: u32,
    /// Stable profile identifier.
    pub id: String,
    /// Semantic version string (`major.minor.patch`).
    pub version: String,
    /// Target script identifier.
    pub script: String,
    /// Letter mappings.
    pub mapping: Vec<TranslitMapping>,
    /// Separator mappings.
    #[serde(default)]
    pub separator: Vec<TranslitSeparator>,
}

/// Kind of evidence behind a pairing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BasisKind {
    /// Reconstructed language written by convention using historical script values.
    Convention,
    /// Language and period directly attested in inscriptions.
    Inscriptions,
}

/// Basis reference in `pairings.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingBasisDef {
    /// Basis classification.
    pub kind: BasisKind,
    /// Identifier of an entry in `basis.toml`.
    pub text_id: String,
}

/// Default rendering options in `pairings.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingDefaults {
    /// Default word separator.
    pub separator: Separator,
    /// Default writing direction hint.
    pub direction: Direction,
    /// Default maximum number of alternative renderings (0 to 16).
    pub max_alternatives: u8,
}

/// Pairing entry from `pairings.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingDef {
    /// Stable pairing identifier.
    pub id: String,
    /// Phonology profile identifier.
    pub phonology: String,
    /// Orthography profile identifier.
    pub orthography: String,
    /// Transliteration profile identifier.
    pub transliteration: String,
    /// Basis reference.
    pub basis: PairingBasisDef,
    /// Default rendering options.
    pub defaults: PairingDefaults,
}

/// Parsed `pairings.toml` file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingsFile {
    /// File format version (must be 1).
    pub format_version: u32,
    /// Pairing entries.
    pub pairing: Vec<PairingDef>,
}

/// Full compiled rule pack payload encoded with `postcard`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RulePackPayload {
    /// Shared sound inventory.
    pub sounds: Vec<SoundDef>,
    /// Cited bibliographic and corpus sources.
    pub sources: Vec<SourceDef>,
    /// Explanatory basis texts.
    pub bases: Vec<BasisDef>,
    /// Script definitions.
    pub scripts: Vec<ScriptFile>,
    /// Phonology profiles.
    pub phonology: Vec<PhonologyProfile>,
    /// Orthography profiles.
    pub orthography: Vec<OrthographyProfile>,
    /// Transliteration profiles.
    pub transliteration: Vec<TranslitProfile>,
    /// Language-to-script pairings.
    pub pairings: Vec<PairingDef>,
    /// Sourced historical links between letters across scripts.
    #[serde(default)]
    pub rune_links: Vec<RuneLinkDef>,
}

/// Kind of historical link between two runes across scripts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuneLinkKind {
    /// Same rune with inherited name and place in the row.
    Same,
    /// Only the rune name continues.
    Name,
    /// Only the sign or its sound value continues.
    Sign,
    /// The `from` sign was formed from the `to` sign.
    Derived,
}

/// Direction of a resolved rune link relative to the queried letter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuneLinkDirection {
    /// Queried letter is the `from` endpoint (for `derived`, it was formed from `letter_id`).
    Outgoing,
    /// Queried letter is the `to` endpoint (for `derived`, `letter_id` was formed from it).
    Incoming,
}

/// Cross-alphabet rune link entry inside `rune-links.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuneLinkDef {
    /// Source letter identifier.
    pub from: String,
    /// Target letter identifier.
    pub to: String,
    /// Historical link classification.
    pub kind: RuneLinkKind,
    /// Cited source identifiers from `sources.toml`.
    pub sources: Vec<String>,
    /// Optional explanatory note (never equating meanings).
    #[serde(default)]
    pub note: Option<String>,
}

/// Wrapper struct matching `rune-links.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuneLinksFile {
    /// Data schema format version (must be `1`).
    pub format_version: u32,
    /// Ordered list of cross-alphabet rune links.
    pub link: Vec<RuneLinkDef>,
}

/// Bidirectional resolved link returned by [`crate::Alphabet::rune_links`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedRuneLink {
    /// Linked letter identifier.
    pub letter_id: String,
    /// Script identifier owning `letter_id`.
    pub script_id: String,
    /// Historical link classification.
    pub kind: RuneLinkKind,
    /// Direction relative to the queried letter.
    pub direction: RuneLinkDirection,
    /// Cited source identifiers from `sources.toml`.
    pub sources: Vec<String>,
    /// Optional explanatory note (never equating meanings).
    pub note: Option<String>,
}

/// Public script summary returned by `Alphabet::scripts`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptInfo {
    /// Stable script identifier.
    pub id: String,
    /// Display name of the script.
    pub name: String,
    /// Optional font requirement note (for variants that share Unicode code points).
    pub font_note: Option<String>,
    /// Letters defined for the script.
    pub letters: Vec<LetterDef>,
    /// Historical row orders keyed by order name.
    pub row_orders: BTreeMap<String, Vec<String>>,
    /// Separators defined for the script.
    pub separators: Vec<ScriptSeparatorDef>,
}

/// Profile ID and semantic version pair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileRef {
    /// Profile identifier.
    pub id: String,
    /// Semantic version string.
    pub version: String,
}

/// Resolved basis attached to a pairing or rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Basis {
    /// Basis classification.
    pub kind: BasisKind,
    /// Identifier of the basis entry.
    pub text_id: String,
    /// Full English basis text.
    pub text: String,
}

/// Public pairing summary returned by `Alphabet::pairings`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairingInfo {
    /// Stable pairing identifier.
    pub id: String,
    /// Phonology profile ID and version.
    pub phonology: ProfileRef,
    /// Orthography profile ID and version.
    pub orthography: ProfileRef,
    /// Transliteration profile ID and version.
    pub transliteration: ProfileRef,
    /// Resolved basis metadata and text.
    pub basis: Basis,
    /// Default rendering options.
    pub defaults: PairingDefaults,
}
