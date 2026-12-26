//! Canonical rune keys joining orthography profile versions and base transliterations.

use std::collections::BTreeSet;
use std::fmt;
use std::ops::Deref;

use crate::Alphabet;
use crate::error::AlphabetError;
use crate::model::Separator;
use crate::rulepack::MAX_ALTERNATIVES_LIMIT;
use crate::writer::WriteRequest;

/// Canonical rune key formatted as `<namespace>@<major>:<transliteration>`, where
/// `<namespace>` is the orthography profile's `key_namespace()` (`key_family` if set,
/// otherwise its `id`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RuneKey(String);

impl RuneKey {
    /// Constructs a rune key from `<namespace>`, `<major>`, and `<transliteration>`.
    pub fn from_parts(orthography: &str, major: &str, transliteration: &str) -> Self {
        Self(format!("{orthography}@{major}:{transliteration}"))
    }

    /// Returns the full canonical key string (`<namespace>@<major>:<transliteration>`).
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Extracts the rune-key namespace (orthography `key_family` or `id`) before `@`, if present.
    pub fn orthography(&self) -> Option<&str> {
        self.0.split_once('@').map(|(ortho, _)| ortho)
    }

    /// Extracts the orthography major version between `@` and `:`, if present.
    pub fn major(&self) -> Option<&str> {
        let (_, rest) = self.0.split_once('@')?;
        rest.split_once(':').map(|(major, _)| major)
    }

    /// Extracts the canonical transliteration suffix after `:`, if present.
    pub fn transliteration(&self) -> Option<&str> {
        let (_, rest) = self.0.split_once('@')?;
        rest.split_once(':').map(|(_, tr)| tr)
    }
}

impl Deref for RuneKey {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl AsRef<str> for RuneKey {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RuneKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<RuneKey> for String {
    fn from(key: RuneKey) -> Self {
        key.0
    }
}

impl PartialEq<str> for RuneKey {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl PartialEq<&str> for RuneKey {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

impl PartialEq<String> for RuneKey {
    fn eq(&self, other: &String) -> bool {
        self.0 == *other
    }
}

/// Computes canonical per-word rune keys for `text` under `pairing` (main rendering plus
/// alternatives for each space-delimited word).
pub(crate) fn rune_keys(
    alphabet: &Alphabet,
    pairing_id: &str,
    text: &str,
) -> Result<Vec<RuneKey>, AlphabetError> {
    let pairing = alphabet
        .pairings()
        .iter()
        .find(|p| p.id == pairing_id)
        .ok_or_else(|| AlphabetError::UnknownPairing {
            id: pairing_id.to_owned(),
        })?;
    let segmented = alphabet.normalise_and_segment(&pairing.phonology.id, text)?;
    let major = pairing.orthography.version.split('.').next().unwrap_or("1");
    let ortho = alphabet
        .orthography_profiles()
        .iter()
        .find(|o| o.id == pairing.orthography.id)
        .ok_or_else(|| AlphabetError::RulePack {
            detail: format!("unknown orthography profile '{}'", pairing.orthography.id),
        })?;
    let key_ns = ortho.key_namespace();

    let mut seen = BTreeSet::new();
    let mut keys = Vec::new();

    for word in segmented
        .normalised_text
        .split(' ')
        .filter(|w| !w.is_empty())
    {
        let rendered = alphabet.write(&WriteRequest {
            text: word,
            pairing: pairing_id,
            separator: Some(Separator::None),
            direction: None,
            max_alternatives: MAX_ALTERNATIVES_LIMIT,
            trace: false,
        })?;

        if seen.insert(rendered.transliteration.clone()) {
            keys.push(RuneKey::from_parts(
                key_ns,
                major,
                &rendered.transliteration,
            ));
        }
        for alt in &rendered.alternatives {
            if seen.insert(alt.transliteration.clone()) {
                keys.push(RuneKey::from_parts(key_ns, major, &alt.transliteration));
            }
        }
    }

    Ok(keys)
}
