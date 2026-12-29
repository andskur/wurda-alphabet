//! Error types and span definitions for the Wurda Alphabet engine.

use std::fmt;

use crate::model::Direction;

/// Byte range in caller-supplied input text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Span {
    /// Start byte offset (inclusive).
    pub start: usize,
    /// End byte offset (exclusive).
    pub end: usize,
}

impl Span {
    /// Creates a new byte span.
    pub const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }
}

/// Runtime error returned by the Alphabet engine.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum AlphabetError {
    /// Requested pairing ID does not exist in the loaded rule pack.
    UnknownPairing {
        /// Unknown pairing identifier.
        id: String,
    },
    /// Requested script ID does not exist in the loaded rule pack.
    UnknownScript {
        /// Unknown script identifier.
        id: String,
    },
    /// Requested phonology profile ID does not exist in the loaded rule pack.
    UnknownPhonology {
        /// Unknown phonology profile identifier.
        id: String,
    },
    /// Nothing remains to write or read after normalisation.
    EmptyInput,
    /// Input exceeds a configured safety limit.
    InputTooLong {
        /// Name of the bounded input field.
        field: String,
        /// Maximum permitted length.
        limit: usize,
    },
    /// Character cannot be segmented by the phonology profile.
    UnmappedInput {
        /// Offending input character.
        character: char,
        /// Byte span of the character in the input.
        span: Span,
    },
    /// Sound remains unmapped after all orthography stages.
    UnmappedSound {
        /// Identifier of the unmapped sound.
        sound: String,
        /// Byte span covered by the sound segment.
        span: Span,
        /// Identifier of the orthography profile.
        profile: String,
    },
    /// Character is neither a letter nor a separator of the script.
    UnknownCharacter {
        /// Offending runic or separator character.
        character: char,
        /// Byte span of the character in the input.
        span: Span,
    },
    /// Requested writing direction is not supported by the orthography profile.
    UnsupportedDirection {
        /// Unsupported direction requested by caller.
        direction: Direction,
        /// Identifier of the orthography profile.
        profile: String,
    },
    /// Rule pack binary failed magic, version, hash, decode, or integrity checks.
    RulePack {
        /// Human-readable description naming the offending header or payload field.
        detail: String,
    },
}

impl AlphabetError {
    /// Returns the stable machine-readable error code defined in the specification.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::UnknownPairing { .. } => "unknown_pairing",
            Self::UnknownScript { .. } => "unknown_script",
            Self::UnknownPhonology { .. } => "unknown_phonology",
            Self::EmptyInput => "empty_input",
            Self::InputTooLong { .. } => "input_too_long",
            Self::UnmappedInput { .. } => "unmapped_input",
            Self::UnmappedSound { .. } => "unmapped_sound",
            Self::UnknownCharacter { .. } => "unknown_character",
            Self::UnsupportedDirection { .. } => "unsupported_direction",
            Self::RulePack { .. } => "rule_pack",
        }
    }
}

impl fmt::Display for AlphabetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownPairing { id } => write!(f, "unknown_pairing: pairing '{id}' not found"),
            Self::UnknownScript { id } => write!(f, "unknown_script: script '{id}' not found"),
            Self::UnknownPhonology { id } => {
                write!(f, "unknown_phonology: phonology profile '{id}' not found")
            }
            Self::EmptyInput => write!(f, "empty_input: nothing to process after normalisation"),
            Self::InputTooLong { field, limit } => {
                write!(f, "input_too_long: field '{field}' exceeds limit {limit}")
            }
            Self::UnmappedInput { character, span } => write!(
                f,
                "unmapped_input: character '{character}' at {}..{}",
                span.start, span.end
            ),
            Self::UnmappedSound {
                sound,
                span,
                profile,
            } => write!(
                f,
                "unmapped_sound: sound '{sound}' at {}..{} in profile '{profile}'",
                span.start, span.end
            ),
            Self::UnknownCharacter { character, span } => write!(
                f,
                "unknown_character: character '{character}' at {}..{}",
                span.start, span.end
            ),
            Self::UnsupportedDirection { direction, profile } => write!(
                f,
                "unsupported_direction: direction '{direction:?}' is not supported by profile '{profile}'"
            ),
            Self::RulePack { detail } => write!(f, "rule_pack: {detail}"),
        }
    }
}

impl std::error::Error for AlphabetError {}
