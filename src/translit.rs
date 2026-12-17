//! Script transliteration between Unicode runes and standard Latin notation.

use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::BTreeMap;

use unicode_normalization::{UnicodeNormalization, is_nfc};

use crate::error::{AlphabetError, Span};
use crate::model::{Direction, ScriptFile, Separator, TranslitProfile};

/// Precomputed bidirectional transliteration tables for a single script profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScriptTransliterator {
    rune_to_latin: BTreeMap<char, String>,
    latin_to_rune: Vec<(String, char)>,
}

impl ScriptTransliterator {
    /// Builds deterministic lookup tables from a validated script and transliteration profile.
    pub(crate) fn from_profile(
        script: &ScriptFile,
        profile: &TranslitProfile,
    ) -> Result<Self, AlphabetError> {
        let mut letter_chars: BTreeMap<&str, (char, Vec<char>)> = BTreeMap::new();
        for letter in &script.letter {
            if let Some(ch_str) = &letter.char
                && let Some(primary) = single_char(ch_str)
            {
                let mut variant_chars = Vec::new();
                for var in &letter.variants {
                    if let Some(v_str) = &var.char
                        && let Some(v_ch) = single_char(v_str)
                    {
                        variant_chars.push(v_ch);
                    }
                }
                letter_chars.insert(letter.id.as_str(), (primary, variant_chars));
            }
        }

        let mut rune_to_latin = BTreeMap::new();
        let mut latin_to_rune = Vec::new();

        for mapping in &profile.mapping {
            let (primary, variant_chars) =
                letter_chars.get(mapping.letter.as_str()).ok_or_else(|| {
                    AlphabetError::RulePack {
                        detail: format!(
                            "transliteration '{}': letter '{}' has no Unicode character",
                            profile.id, mapping.letter
                        ),
                    }
                })?;

            rune_to_latin.insert(*primary, mapping.output.clone());
            for v_ch in variant_chars {
                rune_to_latin
                    .entry(*v_ch)
                    .or_insert_with(|| mapping.output.clone());
            }

            latin_to_rune.push((mapping.output.clone(), *primary));
            for accepted in &mapping.accepted {
                latin_to_rune.push((accepted.clone(), *primary));
            }
        }

        for sep in &profile.separator {
            let sep_ch = single_char(&sep.char).ok_or_else(|| AlphabetError::RulePack {
                detail: format!(
                    "transliteration '{}': invalid separator '{}'",
                    profile.id, sep.char
                ),
            })?;
            rune_to_latin.insert(sep_ch, sep.output.clone());
            latin_to_rune.push((sep.output.clone(), sep_ch));
            for accepted in &sep.accepted {
                latin_to_rune.push((accepted.clone(), sep_ch));
            }
        }

        // Typed separator aliases from the Scripts specification (`:` and `·`) map
        // cleanly when passed directly in runic input, unless already assigned as runes.
        for alias in ['·', ':'] {
            let mut buf = [0u8; 4];
            let alias_str: &str = alias.encode_utf8(&mut buf);
            if profile.separator.iter().any(|s| s.output == alias_str) {
                rune_to_latin
                    .entry(alias)
                    .or_insert_with(|| alias_str.to_owned());
            }
        }

        rune_to_latin.insert(' ', " ".to_owned());
        latin_to_rune.push((" ".to_owned(), ' '));

        // Longest token first; lexicographical tie-break for determinism.
        latin_to_rune.sort_by(|(a_tok, a_ch), (b_tok, b_ch)| {
            Reverse(a_tok.len())
                .cmp(&Reverse(b_tok.len()))
                .then_with(|| a_tok.cmp(b_tok))
                .then_with(|| a_ch.cmp(b_ch))
        });

        Ok(Self {
            rune_to_latin,
            latin_to_rune,
        })
    }

    /// Converts Unicode runes (and script separators) into standard Latin transliteration.
    pub(crate) fn transliterate(&self, runes: &str) -> Result<String, AlphabetError> {
        let mut out = String::with_capacity(runes.len());
        for (start, ch) in runes.char_indices() {
            let mapped =
                self.rune_to_latin
                    .get(&ch)
                    .ok_or_else(|| AlphabetError::UnknownCharacter {
                        character: ch,
                        span: Span::new(start, start + ch.len_utf8()),
                    })?;
            out.push_str(mapped);
        }
        Ok(out)
    }

    /// Converts Latin transliteration (including accepted alternatives) back into runes.
    pub(crate) fn decode_latin(&self, latin: &str) -> Result<String, AlphabetError> {
        let normalized: Cow<'_, str> = if is_nfc(latin) {
            Cow::Borrowed(latin)
        } else {
            Cow::Owned(latin.nfc().collect())
        };

        let input = normalized.as_ref();
        let mut out = String::with_capacity(input.len());
        let mut pos = 0usize;

        while pos < input.len() {
            let rest = &input[pos..];
            if let Some((token, rune_ch)) = self
                .latin_to_rune
                .iter()
                .find(|(token, _)| rest.starts_with(token.as_str()))
            {
                out.push(*rune_ch);
                pos += token.len();
            } else if let Some(ch) = rest.chars().next() {
                return Err(AlphabetError::UnknownCharacter {
                    character: ch,
                    span: Span::new(pos, pos + ch.len_utf8()),
                });
            }
        }

        Ok(out)
    }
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

impl Separator {
    /// Returns the Unicode character for this word separator, or `None` when words run together.
    pub const fn as_rune_char(self) -> Option<char> {
        match self {
            Self::None => None,
            Self::Space => Some(' '),
            Self::SingleDot => Some('᛫'),
            Self::DoubleDot => Some('᛬'),
            Self::Cross => Some('᛭'),
        }
    }

    /// Returns the standard Latin transliteration string for this separator.
    pub const fn as_translit_str(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Space => " ",
            Self::SingleDot => "·",
            Self::DoubleDot => ":",
            Self::Cross => "+",
        }
    }
}

impl Direction {
    /// Returns the renderer direction hint string (`"ltr"`, `"rtl"`, or `"boustrophedon"`).
    ///
    /// Per the specification, engine text is always returned in logical order;
    /// direction is a hint for visual renderers because Unicode has no mirrored rune forms.
    pub const fn as_hint_str(self) -> &'static str {
        match self {
            Self::Ltr => "ltr",
            Self::Rtl => "rtl",
            Self::Boustrophedon => "boustrophedon",
        }
    }
}
