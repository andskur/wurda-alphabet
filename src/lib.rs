#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! Wurda Alphabet engine crate.

mod alphabet;
pub mod error;
pub mod model;
mod phonology;
mod reader;
pub mod rulepack;
mod rules;
mod runekey;
mod translit;
mod writer;

#[cfg(feature = "authoring")]
pub mod authoring;

pub use alphabet::{Alphabet, BUILTIN_RULE_PACK};
pub use error::{AlphabetError, Span};
pub use model::{
    Basis, BasisDef, BasisKind, Boundary, DATA_FORMAT_VERSION, Direction, FeatureSet,
    FlatSegmentPattern, FlatSegmentPatternSpec, LetterDef, LetterNameDef, LetterVariantDef, Manner,
    NormaliseConfig, OrthographyDirection, OrthographyProfile, PackMetadataFile, PairingDef,
    PairingDefaults, PairingInfo, PeriodRange, PhonologyProfile, Place, ProfileRef, ReadExpansion,
    ResolvedRuneLink, RuleAction, RuleCheck, RuleDef, RuleMode, RulePackPayload, RuleStage,
    RuleStatus, RuneLinkDef, RuneLinkDirection, RuneLinkKind, RuneLinksFile, ScriptFile,
    ScriptInfo, ScriptSeparatorDef, SegmentLength, SegmentMapping, SegmentPattern,
    SegmentPatternSpec, SegmentReplacement, Separator, SoundClass, SoundDef, SourceDef,
    SubstitutionRule, TranslitMapping, TranslitProfile, TranslitSeparator, UnicodeNorm,
    VowelBackness, VowelHeight, YesNo,
};
pub use phonology::{PhonologyUnit, PhonologyUnitKind, SegmentedPhonology};
pub use reader::{
    Candidate, CandidateSource, HitKind, Lexicon, LexiconHit, ReadRequest, Reading, WordReading,
};
pub use rulepack::{
    DecodedRulePack, MAX_ALTERNATIVES_LIMIT, MAX_ANY_OF_LEN, MAX_CONTENT_VERSION_LEN,
    MAX_RULE_PACK_PAYLOAD_BYTES, RULE_PACK_FORMAT_MAJOR, RULE_PACK_FORMAT_MINOR, RULE_PACK_MAGIC,
};
pub use rules::{Stage, TraceStep};
pub use runekey::RuneKey;
pub use writer::{
    Alternative, Glyph, PairingRef, Rendering, RuleToggle, Warning, WarningKind, WriteRequest,
};

/// Returns the crate version string.
pub const fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::{Alphabet, version};

    #[test]
    fn version_is_non_empty() {
        assert!(!version().is_empty());
    }

    #[test]
    fn alphabet_is_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Alphabet>();
    }
}
