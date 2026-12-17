//! Script transliteration between Unicode runes and standard Latin notation.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use unicode_normalization::{UnicodeNormalization, char::canonical_combining_class, is_nfc};

use crate::error::{AlphabetError, Span};
use crate::model::{Direction, ScriptFile, Separator, TranslitProfile};

/// Resolved role of a single character in a script transliteration profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ScriptCharTarget {
    /// Primary or variant rune mapped to its base letter and standard Latin output.
    Letter {
        id: String,
        primary_char: char,
        output: String,
    },
    /// Word separator rune or accepted typed separator alias (`·`, `:`, `' '`).
    Separator { output: String },
}

/// Precomputed bidirectional transliteration tables for a single script profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScriptTransliterator {
    rune_to_latin: BTreeMap<char, String>,
    char_targets: BTreeMap<char, ScriptCharTarget>,
    strict_latin_to_rune: Vec<(String, char)>,
    lenient_latin_to_rune: Vec<(String, char)>,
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
        let mut char_targets = BTreeMap::new();
        let mut strict_latin_to_rune = Vec::new();
        let mut lenient_latin_to_rune = Vec::new();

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
            char_targets.insert(
                *primary,
                ScriptCharTarget::Letter {
                    id: mapping.letter.clone(),
                    primary_char: *primary,
                    output: mapping.output.clone(),
                },
            );
            for v_ch in variant_chars {
                rune_to_latin
                    .entry(*v_ch)
                    .or_insert_with(|| mapping.output.clone());
                char_targets
                    .entry(*v_ch)
                    .or_insert_with(|| ScriptCharTarget::Letter {
                        id: mapping.letter.clone(),
                        primary_char: *primary,
                        output: mapping.output.clone(),
                    });
            }

            strict_latin_to_rune.push((mapping.output.clone(), *primary));
            lenient_latin_to_rune.push((mapping.output.clone(), *primary));
            for accepted in &mapping.accepted {
                lenient_latin_to_rune.push((accepted.clone(), *primary));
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
            char_targets.insert(
                sep_ch,
                ScriptCharTarget::Separator {
                    output: sep.output.clone(),
                },
            );
            strict_latin_to_rune.push((sep.output.clone(), sep_ch));
            lenient_latin_to_rune.push((sep.output.clone(), sep_ch));
            for accepted in &sep.accepted {
                lenient_latin_to_rune.push((accepted.clone(), sep_ch));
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
                char_targets
                    .entry(alias)
                    .or_insert_with(|| ScriptCharTarget::Separator {
                        output: alias_str.to_owned(),
                    });
            }
        }

        rune_to_latin.insert(' ', " ".to_owned());
        char_targets.insert(
            ' ',
            ScriptCharTarget::Separator {
                output: " ".to_owned(),
            },
        );
        strict_latin_to_rune.push((" ".to_owned(), ' '));
        lenient_latin_to_rune.push((" ".to_owned(), ' '));

        sort_longest_first(&mut strict_latin_to_rune);
        sort_longest_first(&mut lenient_latin_to_rune);

        Ok(Self {
            rune_to_latin,
            char_targets,
            strict_latin_to_rune,
            lenient_latin_to_rune,
        })
    }

    /// Resolves a single runic or separator character to its letter/separator metadata.
    pub(crate) fn char_target(&self, ch: char) -> Option<&ScriptCharTarget> {
        self.char_targets.get(&ch)
    }

    /// Converts Unicode runes (and script separators) into standard Latin transliteration.
    ///
    /// Only ASCII space (`' '`) is accepted as whitespace; tabs, newlines, and non-breaking
    /// spaces return [`AlphabetError::UnknownCharacter`].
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

    /// Strictly converts canonical Latin transliteration back into Unicode runes (1-to-1 inverse).
    pub(crate) fn decode_latin_strict(&self, latin: &str) -> Result<String, AlphabetError> {
        decode_with_table(&self.strict_latin_to_rune, latin)
    }

    /// Leniently converts Latin transliteration (including accepted input variants) into runes.
    pub(crate) fn decode_latin_lenient(&self, latin: &str) -> Result<String, AlphabetError> {
        decode_with_table(&self.lenient_latin_to_rune, latin)
    }
}

fn sort_longest_first(table: &mut [(String, char)]) {
    table.sort_by(|(a_tok, a_ch), (b_tok, b_ch)| {
        Reverse(a_tok.len())
            .cmp(&Reverse(b_tok.len()))
            .then_with(|| a_tok.cmp(b_tok))
            .then_with(|| a_ch.cmp(b_ch))
    });
}

fn decode_with_table(table: &[(String, char)], latin: &str) -> Result<String, AlphabetError> {
    if is_nfc(latin) {
        return decode_nfc_slice(table, latin);
    }

    // Group non-NFC input into caller-byte-tracked combining clusters so any
    // `unknown_character` error reports the caller's original byte span and char.
    struct Cluster {
        nfc_start: usize,
        orig_start: usize,
        orig_end: usize,
        first_char: char,
    }

    let mut clusters = Vec::new();
    let mut nfc_buf = String::with_capacity(latin.len());
    let mut iter = latin.char_indices().peekable();

    while let Some((orig_start, first_char)) = iter.next() {
        let mut orig_end = orig_start + first_char.len_utf8();
        while let Some(&(next_idx, next_ch)) = iter.peek() {
            if canonical_combining_class(next_ch) == 0 {
                break;
            }
            orig_end = next_idx + next_ch.len_utf8();
            iter.next();
        }
        let nfc_start = nfc_buf.len();
        for ch in latin[orig_start..orig_end].nfc() {
            nfc_buf.push(ch);
        }
        clusters.push(Cluster {
            nfc_start,
            orig_start,
            orig_end,
            first_char,
        });
    }

    let mut out = String::with_capacity(nfc_buf.len());
    let mut cluster_idx = 0usize;

    while cluster_idx < clusters.len() {
        let nfc_pos = clusters[cluster_idx].nfc_start;
        let rest = &nfc_buf[nfc_pos..];
        let matched = table.iter().find_map(|(token, rune_ch)| {
            if !rest.starts_with(token.as_str()) {
                return None;
            }
            let target_nfc_end = nfc_pos + token.len();
            // Tokens only match along cluster boundaries.
            let next_cluster = if target_nfc_end == nfc_buf.len() {
                clusters.len()
            } else {
                clusters[cluster_idx + 1..]
                    .binary_search_by_key(&target_nfc_end, |c| c.nfc_start)
                    .ok()
                    .map(|offset| cluster_idx + 1 + offset)?
            };
            Some((next_cluster, *rune_ch))
        });

        if let Some((next_cluster, rune_ch)) = matched {
            out.push(rune_ch);
            cluster_idx = next_cluster;
        } else {
            let bad = &clusters[cluster_idx];
            // Fall back to raw caller chars in the unmapped cluster so combining marks
            // are reported identically across NFC and NFD inputs with caller spans.
            let raw = &latin[bad.orig_start..bad.orig_end];
            let err = match decode_nfc_slice(table, raw) {
                Err(AlphabetError::UnknownCharacter { character, span }) => {
                    AlphabetError::UnknownCharacter {
                        character,
                        span: Span::new(bad.orig_start + span.start, bad.orig_start + span.end),
                    }
                }
                _ => AlphabetError::UnknownCharacter {
                    character: bad.first_char,
                    span: Span::new(bad.orig_start, bad.orig_end),
                },
            };
            return Err(err);
        }
    }

    Ok(out)
}

fn decode_nfc_slice(table: &[(String, char)], input: &str) -> Result<String, AlphabetError> {
    let mut out = String::with_capacity(input.len());
    let mut pos = 0usize;

    while pos < input.len() {
        let rest = &input[pos..];
        if let Some((token, rune_ch)) = table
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

fn single_char(s: &str) -> Option<char> {
    let mut chars = s.chars();
    let ch = chars.next()?;
    if chars.next().is_none() {
        Some(ch)
    } else {
        None
    }
}

#[allow(dead_code)]
impl Separator {
    /// Returns the Unicode character for this word separator, or `None` when words run together.
    pub(crate) const fn as_rune_char(self) -> Option<char> {
        match self {
            Self::None => None,
            Self::Space => Some(' '),
            Self::SingleDot => Some('᛫'),
            Self::DoubleDot => Some('᛬'),
            Self::Cross => Some('᛭'),
        }
    }

    /// Returns the standard Latin transliteration string for this separator.
    pub(crate) const fn as_translit_str(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Space => " ",
            Self::SingleDot => "·",
            Self::DoubleDot => ":",
            Self::Cross => "+",
        }
    }
}

#[allow(dead_code)]
impl Direction {
    /// Returns the renderer direction hint string (`"ltr"`, `"rtl"`, or `"boustrophedon"`).
    ///
    /// Per the specification, engine text is always returned in logical order;
    /// direction is a hint for visual renderers because Unicode has no mirrored rune forms.
    pub(crate) const fn as_hint_str(self) -> &'static str {
        match self {
            Self::Ltr => "ltr",
            Self::Rtl => "rtl",
            Self::Boustrophedon => "boustrophedon",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Direction, Separator};

    #[test]
    fn separator_and_direction_helpers_match_spec() {
        assert_eq!(Separator::None.as_rune_char(), None);
        assert_eq!(Separator::Space.as_rune_char(), Some(' '));
        assert_eq!(Separator::SingleDot.as_rune_char(), Some('᛫'));
        assert_eq!(Separator::DoubleDot.as_rune_char(), Some('᛬'));
        assert_eq!(Separator::Cross.as_rune_char(), Some('᛭'));

        assert_eq!(Separator::None.as_translit_str(), "");
        assert_eq!(Separator::Space.as_translit_str(), " ");
        assert_eq!(Separator::SingleDot.as_translit_str(), "·");
        assert_eq!(Separator::DoubleDot.as_translit_str(), ":");
        assert_eq!(Separator::Cross.as_translit_str(), "+");

        assert_eq!(Direction::Ltr.as_hint_str(), "ltr");
        assert_eq!(Direction::Rtl.as_hint_str(), "rtl");
        assert_eq!(Direction::Boustrophedon.as_hint_str(), "boustrophedon");
    }
}
