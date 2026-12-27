//! Binary rule pack codec (`WURDARP\0`) and structural integrity checks.
//!
//! # Binary Layout
//!
//! All multi-byte header integers use little-endian byte order:
//!
//! - `0..8`: magic bytes (`b"WURDARP\0"`)
//! - `8..10`: `format_major` (`u16` LE, currently `2`)
//! - `10..12`: `format_minor` (`u16` LE, currently `0`)
//! - `12..14`: `content_version_len` (`u16` LE, `1..=64`)
//! - `14..(14 + len)`: `content_version` (UTF-8 date-plus-counter, e.g. `2026.12.1`)
//! - next 32 bytes: `payload_sha256` (SHA-256 digest of raw `payload` bytes)
//! - next 4 bytes: `payload_len` (`u32` LE, capped at [`MAX_RULE_PACK_PAYLOAD_BYTES`])
//! - remaining `payload_len` bytes: `postcard`-encoded [`RulePackPayload`]

use std::collections::{BTreeMap, BTreeSet};

use sha2::{Digest, Sha256};
use unicode_normalization::is_nfc;

use crate::error::AlphabetError;
use crate::model::{
    BasisDef, Boundary, DATA_FORMAT_VERSION, FlatSegmentPattern, FlatSegmentPatternSpec,
    OrthographyProfile, PairingDef, PhonologyProfile, RuleAction, RuleCheck, RuleDef, RuleMode,
    RulePackPayload, RuleStage, RuleStatus, RuneLinkDef, ScriptFile, SegmentPattern,
    SegmentReplacement, SoundDef, SourceDef, TranslitProfile,
};

/// Magic bytes identifying a Wurda Alphabet rule pack.
pub const RULE_PACK_MAGIC: &[u8; 8] = b"WURDARP\0";

/// Current supported binary rule pack major version.
pub const RULE_PACK_FORMAT_MAJOR: u16 = 2;

/// Current binary rule pack minor version.
pub const RULE_PACK_FORMAT_MINOR: u16 = 0;

/// Maximum allowed byte length of `content_version`.
pub const MAX_CONTENT_VERSION_LEN: usize = 64;

/// Maximum permitted decoded payload size (1 MiB) to guard against DoS packs.
pub const MAX_RULE_PACK_PAYLOAD_BYTES: usize = 1024 * 1024;

/// Maximum number of alternative patterns allowed inside `any_of`.
pub const MAX_ANY_OF_LEN: usize = 16;

/// Maximum number of alternative renderings allowed by the specification.
pub const MAX_ALTERNATIVES_LIMIT: u8 = 16;

/// Decoded rule pack header and verified payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedRulePack {
    /// Binary pack format major version.
    pub format_major: u16,
    /// Binary pack format minor version.
    pub format_minor: u16,
    /// Rule pack content version string.
    pub content_version: String,
    /// Verified payload contents.
    pub payload: RulePackPayload,
}

/// Source-indexed entry passed to shared integrity validation.
pub(crate) struct IndexedItem<'a, T> {
    pub file: &'a str,
    pub index: usize,
    pub item: &'a T,
}

/// Collection of source-indexed items for compile-time or runtime integrity checks.
pub(crate) struct IndexedPayload<'a> {
    pub sources: &'a [IndexedItem<'a, SourceDef>],
    pub bases: &'a [IndexedItem<'a, BasisDef>],
    pub sounds: &'a [IndexedItem<'a, SoundDef>],
    pub scripts: &'a [IndexedItem<'a, ScriptFile>],
    pub phonology: &'a [IndexedItem<'a, PhonologyProfile>],
    pub orthography: &'a [IndexedItem<'a, OrthographyProfile>],
    pub transliteration: &'a [IndexedItem<'a, TranslitProfile>],
    pub pairings: &'a [IndexedItem<'a, PairingDef>],
    pub rune_links: &'a [IndexedItem<'a, RuneLinkDef>],
}

/// Encodes a validated payload into the `WURDARP\0` binary rule pack format.
#[cfg_attr(not(feature = "authoring"), allow(dead_code))]
pub(crate) fn encode_rule_pack(
    content_version: &str,
    payload: &RulePackPayload,
) -> Result<Vec<u8>, AlphabetError> {
    if !is_valid_content_version(content_version) || content_version.len() > MAX_CONTENT_VERSION_LEN
    {
        return Err(AlphabetError::RulePack {
            detail: format!(
                "content_version: expected YYYY.MM.COUNTER (1..={MAX_CONTENT_VERSION_LEN} bytes), got '{content_version}'"
            ),
        });
    }
    let version_len =
        u16::try_from(content_version.len()).map_err(|_| AlphabetError::RulePack {
            detail: "content_version: length overflow".to_string(),
        })?;

    let payload_bytes = postcard::to_stdvec(payload).map_err(|err| AlphabetError::RulePack {
        detail: format!("payload: postcard encode failure: {err}"),
    })?;
    if payload_bytes.len() > MAX_RULE_PACK_PAYLOAD_BYTES {
        return Err(AlphabetError::RulePack {
            detail: format!(
                "payload_len: payload ({} bytes) exceeds limit {MAX_RULE_PACK_PAYLOAD_BYTES}",
                payload_bytes.len()
            ),
        });
    }
    let payload_len = u32::try_from(payload_bytes.len()).map_err(|_| AlphabetError::RulePack {
        detail: "payload_len: payload exceeds u32 maximum".to_string(),
    })?;
    let hash = Sha256::digest(&payload_bytes);

    let total_len = 8 + 2 + 2 + 2 + content_version.len() + 32 + 4 + payload_bytes.len();
    let mut out = Vec::with_capacity(total_len);
    out.extend_from_slice(RULE_PACK_MAGIC);
    out.extend_from_slice(&RULE_PACK_FORMAT_MAJOR.to_le_bytes());
    out.extend_from_slice(&RULE_PACK_FORMAT_MINOR.to_le_bytes());
    out.extend_from_slice(&version_len.to_le_bytes());
    out.extend_from_slice(content_version.as_bytes());
    out.extend_from_slice(&hash);
    out.extend_from_slice(&payload_len.to_le_bytes());
    out.extend_from_slice(&payload_bytes);
    Ok(out)
}

/// Decodes and verifies a `WURDARP\0` binary rule pack from an in-memory byte slice.
pub fn decode_rule_pack(bytes: &[u8]) -> Result<DecodedRulePack, AlphabetError> {
    let mut cursor = 0usize;

    let magic = read_exact(bytes, &mut cursor, 8, "magic")?;
    if magic != RULE_PACK_MAGIC {
        return Err(AlphabetError::RulePack {
            detail: "magic: bad header, expected WURDARP\\0".to_string(),
        });
    }

    let format_major = read_u16(bytes, &mut cursor, "format_major")?;
    let format_minor = read_u16(bytes, &mut cursor, "format_minor")?;
    if format_major != RULE_PACK_FORMAT_MAJOR {
        return Err(AlphabetError::RulePack {
            detail: format!(
                "format_major: unsupported version {format_major} (supported: {RULE_PACK_FORMAT_MAJOR})"
            ),
        });
    }
    if format_minor > RULE_PACK_FORMAT_MINOR {
        return Err(AlphabetError::RulePack {
            detail: format!(
                "format_minor: unsupported version {format_minor} (supported: <= {RULE_PACK_FORMAT_MINOR})"
            ),
        });
    }

    let version_len = usize::from(read_u16(bytes, &mut cursor, "content_version_len")?);
    if version_len == 0 || version_len > MAX_CONTENT_VERSION_LEN {
        return Err(AlphabetError::RulePack {
            detail: format!(
                "content_version_len: expected 1..={MAX_CONTENT_VERSION_LEN}, got {version_len}"
            ),
        });
    }
    let version_bytes = read_exact(bytes, &mut cursor, version_len, "content_version")?;
    let content_version = std::str::from_utf8(version_bytes)
        .map(str::to_owned)
        .map_err(|err| AlphabetError::RulePack {
            detail: format!("content_version: invalid UTF-8: {err}"),
        })?;
    if !is_valid_content_version(&content_version) {
        return Err(AlphabetError::RulePack {
            detail: format!(
                "content_version: expected YYYY.MM.COUNTER format, got '{content_version}'"
            ),
        });
    }

    let expected_hash = read_exact(bytes, &mut cursor, 32, "payload_sha256")?;
    let payload_len = read_u32(bytes, &mut cursor, "payload_len")? as usize;
    if payload_len > MAX_RULE_PACK_PAYLOAD_BYTES {
        return Err(AlphabetError::RulePack {
            detail: format!(
                "payload_len: {payload_len} bytes exceeds maximum {MAX_RULE_PACK_PAYLOAD_BYTES}"
            ),
        });
    }

    let remaining = bytes.len().saturating_sub(cursor);
    if remaining < payload_len {
        return Err(AlphabetError::RulePack {
            detail: format!(
                "payload: truncated data, expected {payload_len} bytes, got {remaining}"
            ),
        });
    }
    if remaining > payload_len {
        return Err(AlphabetError::RulePack {
            detail: format!(
                "payload: unexpected trailing bytes, expected {payload_len} bytes, got {remaining}"
            ),
        });
    }

    let payload_bytes = &bytes[cursor..];
    let actual_hash = Sha256::digest(payload_bytes);
    if actual_hash.as_slice() != expected_hash {
        return Err(AlphabetError::RulePack {
            detail: "payload_sha256: hash mismatch".to_string(),
        });
    }

    let (payload, unconsumed) = postcard::take_from_bytes::<RulePackPayload>(payload_bytes)
        .map_err(|err| AlphabetError::RulePack {
            detail: format!("payload: postcard decode failure: {err}"),
        })?;
    if !unconsumed.is_empty() {
        return Err(AlphabetError::RulePack {
            detail: format!(
                "payload: {} trailing unconsumed bytes in postcard stream",
                unconsumed.len()
            ),
        });
    }

    if let Err((_file, field, detail)) = validate_payload_integrity(&payload) {
        return Err(AlphabetError::RulePack {
            detail: format!("{field}: {detail}"),
        });
    }

    Ok(DecodedRulePack {
        format_major,
        format_minor,
        content_version,
        payload,
    })
}

fn read_exact<'a>(
    bytes: &'a [u8],
    cursor: &mut usize,
    len: usize,
    field: &str,
) -> Result<&'a [u8], AlphabetError> {
    let end = cursor.saturating_add(len);
    if end > bytes.len() {
        return Err(AlphabetError::RulePack {
            detail: format!(
                "{field}: truncated header, needed {end} bytes, got {}",
                bytes.len()
            ),
        });
    }
    let slice = &bytes[*cursor..end];
    *cursor = end;
    Ok(slice)
}

fn read_u16(bytes: &[u8], cursor: &mut usize, field: &str) -> Result<u16, AlphabetError> {
    let raw = read_exact(bytes, cursor, 2, field)?;
    Ok(u16::from_le_bytes([raw[0], raw[1]]))
}

fn read_u32(bytes: &[u8], cursor: &mut usize, field: &str) -> Result<u32, AlphabetError> {
    let raw = read_exact(bytes, cursor, 4, field)?;
    Ok(u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]))
}

/// Validates a decoded runtime payload, returning `(file, field, detail)` on failure.
pub(crate) fn validate_payload_integrity(
    payload: &RulePackPayload,
) -> Result<(), (String, String, String)> {
    let sources: Vec<IndexedItem<'_, SourceDef>> = payload
        .sources
        .iter()
        .enumerate()
        .map(|(index, item)| IndexedItem {
            file: "rule_pack",
            index,
            item,
        })
        .collect();
    let bases: Vec<IndexedItem<'_, BasisDef>> = payload
        .bases
        .iter()
        .enumerate()
        .map(|(index, item)| IndexedItem {
            file: "rule_pack",
            index,
            item,
        })
        .collect();
    let sounds: Vec<IndexedItem<'_, SoundDef>> = payload
        .sounds
        .iter()
        .enumerate()
        .map(|(index, item)| IndexedItem {
            file: "rule_pack",
            index,
            item,
        })
        .collect();
    let scripts: Vec<IndexedItem<'_, ScriptFile>> = payload
        .scripts
        .iter()
        .enumerate()
        .map(|(index, item)| IndexedItem {
            file: "rule_pack",
            index,
            item,
        })
        .collect();
    let phonology: Vec<IndexedItem<'_, PhonologyProfile>> = payload
        .phonology
        .iter()
        .enumerate()
        .map(|(index, item)| IndexedItem {
            file: "rule_pack",
            index,
            item,
        })
        .collect();
    let orthography: Vec<IndexedItem<'_, OrthographyProfile>> = payload
        .orthography
        .iter()
        .enumerate()
        .map(|(index, item)| IndexedItem {
            file: "rule_pack",
            index,
            item,
        })
        .collect();
    let transliteration: Vec<IndexedItem<'_, TranslitProfile>> = payload
        .transliteration
        .iter()
        .enumerate()
        .map(|(index, item)| IndexedItem {
            file: "rule_pack",
            index,
            item,
        })
        .collect();
    let pairings: Vec<IndexedItem<'_, PairingDef>> = payload
        .pairings
        .iter()
        .enumerate()
        .map(|(index, item)| IndexedItem {
            file: "rule_pack",
            index,
            item,
        })
        .collect();
    let rune_links: Vec<IndexedItem<'_, RuneLinkDef>> = payload
        .rune_links
        .iter()
        .enumerate()
        .map(|(index, item)| IndexedItem {
            file: "rule_pack",
            index,
            item,
        })
        .collect();

    validate_indexed_payload(&IndexedPayload {
        sources: &sources,
        bases: &bases,
        sounds: &sounds,
        scripts: &scripts,
        phonology: &phonology,
        orthography: &orthography,
        transliteration: &transliteration,
        pairings: &pairings,
        rune_links: &rune_links,
    })
}

/// Validates schema-equivalent invariants, uniqueness, NFC, and cross-references.
pub(crate) fn validate_indexed_payload(
    indexed: &IndexedPayload<'_>,
) -> Result<(), (String, String, String)> {
    let mut sources = BTreeSet::new();
    for entry in indexed.sources {
        let src = entry.item;
        let idx = entry.index;
        require_non_empty(&src.id, entry.file, &format!("source[{idx}].id"))?;
        require_non_empty(&src.title, entry.file, &format!("source[{idx}].title"))?;
        require_non_empty(
            &src.reference,
            entry.file,
            &format!("source[{idx}].reference"),
        )?;
        if !sources.insert(src.id.as_str()) {
            return Err((
                entry.file.to_owned(),
                format!("source[{idx}].id"),
                format!("duplicate source id '{}'", src.id),
            ));
        }
    }

    let mut bases = BTreeSet::new();
    for entry in indexed.bases {
        let basis = entry.item;
        let idx = entry.index;
        require_non_empty(&basis.id, entry.file, &format!("basis[{idx}].id"))?;
        require_non_empty(&basis.text, entry.file, &format!("basis[{idx}].text"))?;
        if !bases.insert(basis.id.as_str()) {
            return Err((
                entry.file.to_owned(),
                format!("basis[{idx}].id"),
                format!("duplicate basis id '{}'", basis.id),
            ));
        }
        for (s_idx, src) in basis.sources.iter().enumerate() {
            if !sources.contains(src.as_str()) {
                return Err((
                    entry.file.to_owned(),
                    format!("basis[{idx}].sources[{s_idx}]"),
                    format!("unknown source '{src}'"),
                ));
            }
        }
    }

    let mut sounds = BTreeSet::new();
    for entry in indexed.sounds {
        let snd = entry.item;
        let idx = entry.index;
        require_non_empty(&snd.id, entry.file, &format!("sound[{idx}].id"))?;
        require_nfc(&snd.id, entry.file, &format!("sound[{idx}].id"))?;
        require_non_empty(&snd.ipa, entry.file, &format!("sound[{idx}].ipa"))?;
        require_nfc(&snd.ipa, entry.file, &format!("sound[{idx}].ipa"))?;
        if !sounds.insert(snd.id.as_str()) {
            return Err((
                entry.file.to_owned(),
                format!("sound[{idx}].id"),
                format!("duplicate sound id '{}'", snd.id),
            ));
        }
        for (s_idx, src) in snd.sources.iter().enumerate() {
            if !sources.contains(src.as_str()) {
                return Err((
                    entry.file.to_owned(),
                    format!("sound[{idx}].sources[{s_idx}]"),
                    format!("unknown source '{src}'"),
                ));
            }
        }
    }

    struct ScriptSymbols<'a> {
        letters: BTreeSet<&'a str>,
        letter_defs: BTreeMap<&'a str, &'a crate::model::LetterDef>,
        separators: BTreeSet<&'a str>,
    }

    let mut script_symbols: BTreeMap<&str, ScriptSymbols<'_>> = BTreeMap::new();
    for entry in indexed.scripts {
        let script = entry.item;
        let file = entry.file;
        require_format_version(script.format_version, file, "format_version")?;
        require_non_empty(&script.id, file, "id")?;
        require_non_empty(&script.name, file, "name")?;
        if let Some(font_note) = &script.font_note {
            require_non_empty(font_note, file, "font_note")?;
            require_nfc(font_note, file, "font_note")?;
        }
        if script_symbols.contains_key(script.id.as_str()) {
            return Err((
                file.to_owned(),
                "id".to_owned(),
                format!("duplicate script id '{}'", script.id),
            ));
        }
        if script.letter.is_empty() {
            return Err((
                file.to_owned(),
                "letter".to_owned(),
                "script must define at least one letter".to_owned(),
            ));
        }

        let mut sep_ids = BTreeSet::new();
        let mut sep_chars = BTreeSet::new();
        for (s_idx, sep) in script.separator.iter().enumerate() {
            require_non_empty(&sep.id, file, &format!("separator[{s_idx}].id"))?;
            if !sep_ids.insert(sep.id.as_str()) {
                return Err((
                    file.to_owned(),
                    format!("separator[{s_idx}].id"),
                    format!("duplicate separator id '{}'", sep.id),
                ));
            }
            require_single_scalar(&sep.char, file, &format!("separator[{s_idx}].char"))?;
            require_nfc(&sep.char, file, &format!("separator[{s_idx}].char"))?;
            sep_chars.insert(sep.char.as_str());
        }

        let mut letters = BTreeSet::new();
        let mut letter_defs = BTreeMap::new();
        for (l_idx, letter) in script.letter.iter().enumerate() {
            require_non_empty(&letter.id, file, &format!("letter[{l_idx}].id"))?;
            if !letters.insert(letter.id.as_str()) {
                return Err((
                    file.to_owned(),
                    format!("letter[{l_idx}].id"),
                    format!(
                        "duplicate letter id '{}' in script '{}'",
                        letter.id, script.id
                    ),
                ));
            }
            letter_defs.insert(letter.id.as_str(), letter);
            if let Some(ch) = &letter.char {
                require_single_scalar(ch, file, &format!("letter[{l_idx}].char"))?;
                require_nfc(ch, file, &format!("letter[{l_idx}].char"))?;
            }
            require_non_empty(&letter.translit, file, &format!("letter[{l_idx}].translit"))?;
            require_nfc(&letter.translit, file, &format!("letter[{l_idx}].translit"))?;
            for (a_idx, alt) in letter.accepted_translit.iter().enumerate() {
                require_non_empty(
                    alt,
                    file,
                    &format!("letter[{l_idx}].accepted_translit[{a_idx}]"),
                )?;
                require_nfc(
                    alt,
                    file,
                    &format!("letter[{l_idx}].accepted_translit[{a_idx}]"),
                )?;
            }
            for (snd_idx, snd) in letter.sounds.iter().enumerate() {
                if !sounds.contains(snd.as_str()) {
                    return Err((
                        file.to_owned(),
                        format!("letter[{l_idx}].sounds[{snd_idx}]"),
                        format!("unknown sound '{snd}'"),
                    ));
                }
            }
            if letter.names.is_empty() {
                return Err((
                    file.to_owned(),
                    format!("letter[{l_idx}].names"),
                    "letter must cite at least one name".to_owned(),
                ));
            }
            for (n_idx, name) in letter.names.iter().enumerate() {
                require_non_empty(
                    &name.name,
                    file,
                    &format!("letter[{l_idx}].names[{n_idx}].name"),
                )?;
                if !sources.contains(name.source.as_str()) {
                    return Err((
                        file.to_owned(),
                        format!("letter[{l_idx}].names[{n_idx}].source"),
                        format!("unknown source '{}'", name.source),
                    ));
                }
            }
            if letter.sources.is_empty() {
                return Err((
                    file.to_owned(),
                    format!("letter[{l_idx}].sources"),
                    "letter must cite at least one source".to_owned(),
                ));
            }
            for (s_idx, src) in letter.sources.iter().enumerate() {
                if !sources.contains(src.as_str()) {
                    return Err((
                        file.to_owned(),
                        format!("letter[{l_idx}].sources[{s_idx}]"),
                        format!("unknown source '{src}'"),
                    ));
                }
            }
            for (v_idx, var) in letter.variants.iter().enumerate() {
                require_non_empty(
                    &var.id,
                    file,
                    &format!("letter[{l_idx}].variants[{v_idx}].id"),
                )?;
                if let Some(ch) = &var.char {
                    require_single_scalar(
                        ch,
                        file,
                        &format!("letter[{l_idx}].variants[{v_idx}].char"),
                    )?;
                    require_nfc(ch, file, &format!("letter[{l_idx}].variants[{v_idx}].char"))?;
                }
                if !sources.contains(var.source.as_str()) {
                    return Err((
                        file.to_owned(),
                        format!("letter[{l_idx}].variants[{v_idx}].source"),
                        format!("unknown source '{}'", var.source),
                    ));
                }
            }
        }

        for (order_name, order_ids) in &script.row_orders {
            for (o_idx, lid) in order_ids.iter().enumerate() {
                if !letters.contains(lid.as_str()) {
                    return Err((
                        file.to_owned(),
                        format!("row_orders.{order_name}[{o_idx}]"),
                        format!("unknown letter '{lid}' in script '{}'", script.id),
                    ));
                }
            }
        }
        script_symbols.insert(
            script.id.as_str(),
            ScriptSymbols {
                letters,
                letter_defs,
                separators: sep_chars,
            },
        );
    }

    let mut phon_ids = BTreeSet::new();
    for entry in indexed.phonology {
        let phon = entry.item;
        let file = entry.file;
        require_format_version(phon.format_version, file, "format_version")?;
        require_non_empty(&phon.id, file, "id")?;
        require_semver(&phon.version, file, "version")?;
        require_non_empty(&phon.language, file, "language")?;
        require_non_empty(&phon.notation, file, "notation")?;
        if !phon_ids.insert(phon.id.as_str()) {
            return Err((
                file.to_owned(),
                "id".to_owned(),
                format!("duplicate phonology profile id '{}'", phon.id),
            ));
        }
        for (s_idx, src) in phon.sources.iter().enumerate() {
            if !sources.contains(src.as_str()) {
                return Err((
                    file.to_owned(),
                    format!("sources[{s_idx}]"),
                    format!("unknown source '{src}'"),
                ));
            }
        }
        for (sub_idx, sub) in phon.normalise.substitutions.iter().enumerate() {
            require_non_empty(
                &sub.from,
                file,
                &format!("normalise.substitutions[{sub_idx}].from"),
            )?;
            require_nfc(
                &sub.from,
                file,
                &format!("normalise.substitutions[{sub_idx}].from"),
            )?;
            require_nfc(
                &sub.to,
                file,
                &format!("normalise.substitutions[{sub_idx}].to"),
            )?;
            if let Some(absent) = &sub.only_if_absent {
                require_non_empty(
                    absent,
                    file,
                    &format!("normalise.substitutions[{sub_idx}].only_if_absent"),
                )?;
                require_nfc(
                    absent,
                    file,
                    &format!("normalise.substitutions[{sub_idx}].only_if_absent"),
                )?;
            }
            if sub.proposed && sub.sources.is_empty() {
                return Err((
                    file.to_owned(),
                    format!("normalise.substitutions[{sub_idx}].sources"),
                    format!(
                        "proposed substitution '{}' -> '{}' must cite at least one source",
                        sub.from, sub.to
                    ),
                ));
            }
            for (s_idx, src) in sub.sources.iter().enumerate() {
                if !sources.contains(src.as_str()) {
                    return Err((
                        file.to_owned(),
                        format!("normalise.substitutions[{sub_idx}].sources[{s_idx}]"),
                        format!("unknown source '{src}'"),
                    ));
                }
            }
        }
        if phon.segment.is_empty() {
            return Err((
                file.to_owned(),
                "segment".to_owned(),
                "phonology profile must define at least one segment mapping".to_owned(),
            ));
        }
        let mut seen_notations = BTreeSet::new();
        for (seg_idx, seg) in phon.segment.iter().enumerate() {
            require_non_empty(&seg.notation, file, &format!("segment[{seg_idx}].notation"))?;
            require_nfc(&seg.notation, file, &format!("segment[{seg_idx}].notation"))?;
            if !seen_notations.insert(seg.notation.as_str()) {
                return Err((
                    file.to_owned(),
                    format!("segment[{seg_idx}].notation"),
                    format!("duplicate segment notation '{}'", seg.notation),
                ));
            }
            if seg.proposed && seg.sources.is_empty() {
                return Err((
                    file.to_owned(),
                    format!("segment[{seg_idx}].sources"),
                    format!(
                        "proposed segment mapping '{}' must cite at least one source",
                        seg.notation
                    ),
                ));
            }
            for (s_idx, src) in seg.sources.iter().enumerate() {
                if !sources.contains(src.as_str()) {
                    return Err((
                        file.to_owned(),
                        format!("segment[{seg_idx}].sources[{s_idx}]"),
                        format!("unknown source '{src}'"),
                    ));
                }
            }
            if is_boundary_str(&seg.sound) {
                if seg.features.is_some() {
                    return Err((
                        file.to_owned(),
                        format!("segment[{seg_idx}].features"),
                        format!(
                            "boundary segment '{}' ('{}') cannot specify features",
                            seg.notation, seg.sound
                        ),
                    ));
                }
            } else if !sounds.contains(seg.sound.as_str()) {
                return Err((
                    file.to_owned(),
                    format!("segment[{seg_idx}].sound"),
                    format!("unknown sound '{}'", seg.sound),
                ));
            }
        }
        validate_rules(&phon.rule, file, true, &sources, &sounds, None)?;
    }

    let mut ortho_by_id: BTreeMap<&str, &OrthographyProfile> = BTreeMap::new();
    let mut family_majors: BTreeMap<&str, (&str, &str)> = BTreeMap::new();
    for entry in indexed.orthography {
        let ortho = entry.item;
        let file = entry.file;
        require_format_version(ortho.format_version, file, "format_version")?;
        require_non_empty(&ortho.id, file, "id")?;
        require_semver(&ortho.version, file, "version")?;
        if let Some(family) = &ortho.key_family {
            require_non_empty(family, file, "key_family")?;
            require_nfc(family, file, "key_family")?;
            require_id_pattern(family, file, "key_family")?;
            let major = ortho.version.split('.').next().unwrap_or("1");
            if let Some(&(prev_major, prev_id)) = family_majors.get(family.as_str()) {
                if prev_major != major {
                    return Err((
                        file.to_owned(),
                        "key_family".to_owned(),
                        format!(
                            "orthography profiles in key_family '{family}' must share the same major version (saw '{prev_major}' in '{prev_id}' and '{major}' in '{}')",
                            ortho.id
                        ),
                    ));
                }
            } else {
                family_majors.insert(family.as_str(), (major, ortho.id.as_str()));
            }
        }
        if ortho_by_id.insert(ortho.id.as_str(), ortho).is_some() {
            return Err((
                file.to_owned(),
                "id".to_owned(),
                format!("duplicate orthography profile id '{}'", ortho.id),
            ));
        }
        if ortho.period.from > ortho.period.to {
            return Err((
                file.to_owned(),
                "period".to_owned(),
                format!(
                    "period.from ({}) exceeds period.to ({})",
                    ortho.period.from, ortho.period.to
                ),
            ));
        }
        let syms = script_symbols.get(ortho.script.as_str()).ok_or_else(|| {
            (
                file.to_owned(),
                "script".to_owned(),
                format!("unknown script '{}'", ortho.script),
            )
        })?;
        for (s_idx, src) in ortho.sources.iter().enumerate() {
            if !sources.contains(src.as_str()) {
                return Err((
                    file.to_owned(),
                    format!("sources[{s_idx}]"),
                    format!("unknown source '{src}'"),
                ));
            }
        }
        if let Some(dir) = &ortho.direction {
            require_non_empty(&dir.id, file, "direction.id")?;
            require_non_empty(&dir.note, file, "direction.note")?;
            require_nfc(&dir.note, file, "direction.note")?;
            if let Some(status_note) = &dir.status_note {
                require_non_empty(status_note, file, "direction.status_note")?;
                require_nfc(status_note, file, "direction.status_note")?;
            }
            if dir.mode != RuleMode::Default {
                return Err((
                    file.to_owned(),
                    "direction.mode".to_owned(),
                    "direction rule mode must be 'default'".to_owned(),
                ));
            }
            if !matches!(dir.status, RuleStatus::Attested | RuleStatus::Convention) {
                return Err((
                    file.to_owned(),
                    "direction.status".to_owned(),
                    "direction rule status must be 'attested' or 'convention'".to_owned(),
                ));
            }
            if dir.supported.is_empty() || !dir.supported.contains(&dir.default) {
                return Err((
                    file.to_owned(),
                    "direction.supported".to_owned(),
                    "direction.supported must include direction.default".to_owned(),
                ));
            }
            if dir.sources.is_empty() {
                return Err((
                    file.to_owned(),
                    "direction.sources".to_owned(),
                    "direction rule must cite at least one source".to_owned(),
                ));
            }
            for (s_idx, src) in dir.sources.iter().enumerate() {
                if !sources.contains(src.as_str()) {
                    return Err((
                        file.to_owned(),
                        format!("direction.sources[{s_idx}]"),
                        format!("unknown source '{src}'"),
                    ));
                }
            }
        }
        if ortho.rule.is_empty() {
            return Err((
                file.to_owned(),
                "rule".to_owned(),
                "orthography profile must define at least one rule".to_owned(),
            ));
        }
        validate_rules(
            &ortho.rule,
            file,
            false,
            &sources,
            &sounds,
            Some(&syms.letters),
        )?;
    }

    for entry in indexed.orthography {
        let ortho = entry.item;
        if let Some(family) = &ortho.key_family
            && let Some(other) = ortho_by_id.get(family.as_str())
            && other.key_family.as_deref() != Some(family.as_str())
        {
            return Err((
                entry.file.to_owned(),
                "key_family".to_owned(),
                format!(
                    "key_family '{family}' collides with orthography profile id '{}' that does not share this key_family",
                    other.id
                ),
            ));
        }
    }

    let mut translit_ids = BTreeSet::new();
    let mut seen_translit_scripts = BTreeSet::new();
    for entry in indexed.transliteration {
        let tr = entry.item;
        let file = entry.file;
        require_format_version(tr.format_version, file, "format_version")?;
        require_non_empty(&tr.id, file, "id")?;
        require_semver(&tr.version, file, "version")?;
        if !translit_ids.insert(tr.id.as_str()) {
            return Err((
                file.to_owned(),
                "id".to_owned(),
                format!("duplicate transliteration profile id '{}'", tr.id),
            ));
        }
        let syms = script_symbols.get(tr.script.as_str()).ok_or_else(|| {
            (
                file.to_owned(),
                "script".to_owned(),
                format!("unknown script '{}'", tr.script),
            )
        })?;
        if !seen_translit_scripts.insert(tr.script.as_str()) {
            return Err((
                file.to_owned(),
                "script".to_owned(),
                format!(
                    "multiple transliteration profiles for script '{}' are not supported",
                    tr.script
                ),
            ));
        }
        if tr.mapping.is_empty() {
            return Err((
                file.to_owned(),
                "mapping".to_owned(),
                "transliteration profile must define at least one mapping".to_owned(),
            ));
        }
        let mut mapped_letters = BTreeSet::new();
        let mut seen_outputs = BTreeSet::new();
        let mut seen_inputs = BTreeSet::new();
        let mut strict_outputs: Vec<(&str, String)> = Vec::new();
        for (m_idx, m) in tr.mapping.iter().enumerate() {
            let letter_def = syms.letter_defs.get(m.letter.as_str()).ok_or_else(|| {
                (
                    file.to_owned(),
                    format!("mapping[{m_idx}].letter"),
                    format!("unknown letter '{}' in script '{}'", m.letter, tr.script),
                )
            })?;
            if letter_def.char.is_none() {
                return Err((
                    file.to_owned(),
                    format!("mapping[{m_idx}].letter"),
                    format!("letter '{}' has no Unicode code point", m.letter),
                ));
            }
            if !mapped_letters.insert(m.letter.as_str()) {
                return Err((
                    file.to_owned(),
                    format!("mapping[{m_idx}].letter"),
                    format!("duplicate mapping for letter '{}'", m.letter),
                ));
            }
            require_non_empty(&m.output, file, &format!("mapping[{m_idx}].output"))?;
            require_nfc(&m.output, file, &format!("mapping[{m_idx}].output"))?;
            if m.output != letter_def.translit {
                return Err((
                    file.to_owned(),
                    format!("mapping[{m_idx}].output"),
                    format!(
                        "output '{}' does not match script letter translit '{}'",
                        m.output, letter_def.translit
                    ),
                ));
            }
            let expected_accepted: BTreeSet<&str> = letter_def
                .accepted_translit
                .iter()
                .map(String::as_str)
                .collect();
            let actual_accepted: BTreeSet<&str> = m.accepted.iter().map(String::as_str).collect();
            if actual_accepted != expected_accepted || m.accepted.len() != actual_accepted.len() {
                return Err((
                    file.to_owned(),
                    format!("mapping[{m_idx}].accepted"),
                    format!(
                        "accepted tokens for '{}' do not match script accepted_translit",
                        m.letter
                    ),
                ));
            }
            if !seen_outputs.insert(m.output.as_str()) {
                return Err((
                    file.to_owned(),
                    format!("mapping[{m_idx}].output"),
                    format!("duplicate transliteration output '{}'", m.output),
                ));
            }
            if !seen_inputs.insert(m.output.as_str()) {
                return Err((
                    file.to_owned(),
                    format!("mapping[{m_idx}].output"),
                    format!(
                        "transliteration token '{}' collides with accepted input",
                        m.output
                    ),
                ));
            }
            strict_outputs.push((m.output.as_str(), format!("mapping[{m_idx}].output")));
            for (a_idx, acc) in m.accepted.iter().enumerate() {
                require_non_empty(acc, file, &format!("mapping[{m_idx}].accepted[{a_idx}]"))?;
                require_nfc(acc, file, &format!("mapping[{m_idx}].accepted[{a_idx}]"))?;
                if !seen_inputs.insert(acc.as_str()) {
                    return Err((
                        file.to_owned(),
                        format!("mapping[{m_idx}].accepted[{a_idx}]"),
                        format!(
                            "accepted transliteration token '{acc}' collides with another token"
                        ),
                    ));
                }
            }
        }
        for (letter_id, letter_def) in &syms.letter_defs {
            if letter_def.char.is_some() && !mapped_letters.contains(letter_id) {
                return Err((
                    file.to_owned(),
                    "mapping".to_owned(),
                    format!("missing transliteration mapping for coded letter '{letter_id}'"),
                ));
            }
        }
        let mut seen_seps = BTreeSet::new();
        for (s_idx, sep) in tr.separator.iter().enumerate() {
            require_single_scalar(&sep.char, file, &format!("separator[{s_idx}].char"))?;
            require_nfc(&sep.char, file, &format!("separator[{s_idx}].char"))?;
            if !syms.separators.contains(sep.char.as_str()) {
                return Err((
                    file.to_owned(),
                    format!("separator[{s_idx}].char"),
                    format!(
                        "separator '{}' is not defined in script '{}'",
                        sep.char, tr.script
                    ),
                ));
            }
            if !seen_seps.insert(sep.char.as_str()) {
                return Err((
                    file.to_owned(),
                    format!("separator[{s_idx}].char"),
                    format!("duplicate separator mapping '{}'", sep.char),
                ));
            }
            require_non_empty(&sep.output, file, &format!("separator[{s_idx}].output"))?;
            require_nfc(&sep.output, file, &format!("separator[{s_idx}].output"))?;
            if !seen_outputs.insert(sep.output.as_str()) {
                return Err((
                    file.to_owned(),
                    format!("separator[{s_idx}].output"),
                    format!("duplicate transliteration output '{}'", sep.output),
                ));
            }
            if !seen_inputs.insert(sep.output.as_str()) {
                return Err((
                    file.to_owned(),
                    format!("separator[{s_idx}].output"),
                    format!(
                        "separator output '{}' collides with another input token",
                        sep.output
                    ),
                ));
            }
            strict_outputs.push((sep.output.as_str(), format!("separator[{s_idx}].output")));
            for (a_idx, acc) in sep.accepted.iter().enumerate() {
                require_non_empty(acc, file, &format!("separator[{s_idx}].accepted[{a_idx}]"))?;
                require_nfc(acc, file, &format!("separator[{s_idx}].accepted[{a_idx}]"))?;
                if !seen_inputs.insert(acc.as_str()) {
                    return Err((
                        file.to_owned(),
                        format!("separator[{s_idx}].accepted[{a_idx}]"),
                        format!("accepted separator token '{acc}' collides with another token"),
                    ));
                }
            }
        }
        for (idx, (tok, field)) in strict_outputs.iter().enumerate() {
            if tok.starts_with(' ') || " ".starts_with(tok) {
                return Err((
                    file.to_owned(),
                    field.clone(),
                    format!("strict transliteration output '{tok}' conflicts with ASCII space"),
                ));
            }
            for (other_idx, (other_tok, _)) in strict_outputs.iter().enumerate() {
                if idx != other_idx && tok.starts_with(other_tok) {
                    return Err((
                        file.to_owned(),
                        field.clone(),
                        format!(
                            "strict transliteration output '{tok}' is not prefix-free (starts with '{other_tok}')"
                        ),
                    ));
                }
            }
        }
    }

    let mut pairing_ids = BTreeSet::new();
    for entry in indexed.pairings {
        let pairing = entry.item;
        let idx = entry.index;
        let file = entry.file;
        require_non_empty(&pairing.id, file, &format!("pairing[{idx}].id"))?;
        if !pairing_ids.insert(pairing.id.as_str()) {
            return Err((
                file.to_owned(),
                format!("pairing[{idx}].id"),
                format!("duplicate pairing id '{}'", pairing.id),
            ));
        }
        if !phon_ids.contains(pairing.phonology.as_str()) {
            return Err((
                file.to_owned(),
                format!("pairing[{idx}].phonology"),
                format!("unknown phonology profile '{}'", pairing.phonology),
            ));
        }
        let ortho = ortho_by_id
            .get(pairing.orthography.as_str())
            .ok_or_else(|| {
                (
                    file.to_owned(),
                    format!("pairing[{idx}].orthography"),
                    format!("unknown orthography profile '{}'", pairing.orthography),
                )
            })?;
        if let Some(dir) = &ortho.direction
            && pairing.defaults.direction != dir.default
        {
            return Err((
                file.to_owned(),
                format!("pairing[{idx}].defaults.direction"),
                format!(
                    "pairing default direction '{:?}' does not match orthography '{}' direction default '{:?}'",
                    pairing.defaults.direction, ortho.id, dir.default
                ),
            ));
        }
        if !translit_ids.contains(pairing.transliteration.as_str()) {
            return Err((
                file.to_owned(),
                format!("pairing[{idx}].transliteration"),
                format!(
                    "unknown transliteration profile '{}'",
                    pairing.transliteration
                ),
            ));
        }
        if !bases.contains(pairing.basis.text_id.as_str()) {
            return Err((
                file.to_owned(),
                format!("pairing[{idx}].basis.text_id"),
                format!("unknown basis text_id '{}'", pairing.basis.text_id),
            ));
        }
        if pairing.defaults.max_alternatives > MAX_ALTERNATIVES_LIMIT {
            return Err((
                file.to_owned(),
                format!("pairing[{idx}].defaults.max_alternatives"),
                format!(
                    "max_alternatives {} exceeds limit {MAX_ALTERNATIVES_LIMIT}",
                    pairing.defaults.max_alternatives
                ),
            ));
        }
    }

    let mut all_letters: BTreeSet<&str> = BTreeSet::new();
    for entry in indexed.scripts {
        for letter in &entry.item.letter {
            all_letters.insert(letter.id.as_str());
        }
    }
    let mut seen_links: Vec<(&str, &str, crate::model::RuneLinkKind)> = Vec::new();
    for entry in indexed.rune_links {
        let link = entry.item;
        let idx = entry.index;
        let file = entry.file;
        require_non_empty(&link.from, file, &format!("link[{idx}].from"))?;
        require_non_empty(&link.to, file, &format!("link[{idx}].to"))?;
        if !all_letters.contains(link.from.as_str()) {
            return Err((
                file.to_owned(),
                format!("link[{idx}].from"),
                format!("unknown letter id '{}'", link.from),
            ));
        }
        if !all_letters.contains(link.to.as_str()) {
            return Err((
                file.to_owned(),
                format!("link[{idx}].to"),
                format!("unknown letter id '{}'", link.to),
            ));
        }
        if link.from == link.to {
            return Err((
                file.to_owned(),
                format!("link[{idx}].to"),
                format!("self-link is not allowed for '{}'", link.from),
            ));
        }
        if link.sources.is_empty() {
            return Err((
                file.to_owned(),
                format!("link[{idx}].sources"),
                "rune link must cite at least one source".to_owned(),
            ));
        }
        for (s_idx, src) in link.sources.iter().enumerate() {
            if !sources.contains(src.as_str()) {
                return Err((
                    file.to_owned(),
                    format!("link[{idx}].sources[{s_idx}]"),
                    format!("unknown source '{src}'"),
                ));
            }
        }
        if let Some(note) = &link.note {
            require_non_empty(note, file, &format!("link[{idx}].note"))?;
            require_nfc(note, file, &format!("link[{idx}].note"))?;
        }
        let key = (link.from.as_str(), link.to.as_str(), link.kind);
        if seen_links.contains(&key) {
            return Err((
                file.to_owned(),
                format!("link[{idx}]"),
                format!(
                    "duplicate rune link '{}' -> '{}' ({:?})",
                    link.from, link.to, link.kind
                ),
            ));
        }
        seen_links.push(key);
    }

    Ok(())
}

fn validate_rules(
    rules: &[RuleDef],
    file: &str,
    is_phonology: bool,
    sources: &BTreeSet<&str>,
    sounds: &BTreeSet<&str>,
    letters: Option<&BTreeSet<&str>>,
) -> Result<(), (String, String, String)> {
    let mut rule_ids = BTreeSet::new();
    for (r_idx, rule) in rules.iter().enumerate() {
        require_non_empty(&rule.id, file, &format!("rule[{r_idx}].id"))?;
        require_non_empty(&rule.note, file, &format!("rule[{r_idx}].note"))?;
        if let Some(warning) = &rule.warning {
            require_non_empty(warning, file, &format!("rule[{r_idx}].warning"))?;
            require_nfc(warning, file, &format!("rule[{r_idx}].warning"))?;
        }
        if !rule_ids.insert(rule.id.as_str()) {
            return Err((
                file.to_owned(),
                format!("rule[{r_idx}].id"),
                format!("duplicate rule id '{}'", rule.id),
            ));
        }
        if is_phonology && rule.stage != RuleStage::Phonology {
            return Err((
                file.to_owned(),
                format!("rule[{r_idx}].stage"),
                "phonology rule stage must be 'phonology'".to_owned(),
            ));
        }
        if !is_phonology && rule.stage == RuleStage::Phonology {
            return Err((
                file.to_owned(),
                format!("rule[{r_idx}].stage"),
                "orthography rule stage cannot be 'phonology'".to_owned(),
            ));
        }
        if rule.status == RuleStatus::ToConfirm && rule.check != RuleCheck::Pending {
            return Err((
                file.to_owned(),
                format!("rule[{r_idx}].check"),
                "rules with status 'to_confirm' must have check = 'pending'".to_owned(),
            ));
        }
        if let Some(target_id) = &rule.replaces {
            require_non_empty(target_id, file, &format!("rule[{r_idx}].replaces"))?;
            if rule.mode != RuleMode::Variant {
                return Err((
                    file.to_owned(),
                    format!("rule[{r_idx}].replaces"),
                    format!(
                        "only 'variant' rules may declare replaces (rule '{}' is '{:?}')",
                        rule.id, rule.mode
                    ),
                ));
            }
            let target = rules.iter().find(|r| r.id == *target_id).ok_or_else(|| {
                (
                    file.to_owned(),
                    format!("rule[{r_idx}].replaces"),
                    format!("unknown replaced rule '{target_id}'"),
                )
            })?;
            if target.mode != RuleMode::Default {
                return Err((
                    file.to_owned(),
                    format!("rule[{r_idx}].replaces"),
                    format!(
                        "replaced rule '{target_id}' must have mode = 'default' (found '{:?}')",
                        target.mode
                    ),
                ));
            }
            if target.stage != rule.stage {
                return Err((
                    file.to_owned(),
                    format!("rule[{r_idx}].replaces"),
                    format!(
                        "replaced rule '{target_id}' is in stage '{:?}' while '{}' is in stage '{:?}'",
                        target.stage, rule.id, rule.stage
                    ),
                ));
            }
        }
        for (s_idx, sid) in rule.skip_if_word_has.iter().enumerate() {
            require_non_empty(
                sid,
                file,
                &format!("rule[{r_idx}].skip_if_word_has[{s_idx}]"),
            )?;
            if !sounds.contains(sid.as_str()) {
                return Err((
                    file.to_owned(),
                    format!("rule[{r_idx}].skip_if_word_has[{s_idx}]"),
                    format!("unknown sound id '{sid}' in skip_if_word_has"),
                ));
            }
        }
        if let Some(since) = &rule.since {
            require_semver(since, file, &format!("rule[{r_idx}].since"))?;
        }
        if rule.sources.is_empty() {
            return Err((
                file.to_owned(),
                format!("rule[{r_idx}].sources"),
                "rule must cite at least one source".to_owned(),
            ));
        }
        for (s_idx, src) in rule.sources.iter().enumerate() {
            if !sources.contains(src.as_str()) {
                return Err((
                    file.to_owned(),
                    format!("rule[{r_idx}].sources[{s_idx}]"),
                    format!("unknown source '{src}'"),
                ));
            }
        }
        if rule.r#match.is_empty() || rule.r#match.len() > 4 {
            return Err((
                file.to_owned(),
                format!("rule[{r_idx}].match"),
                format!(
                    "rule match length must be 1..=4, got {}",
                    rule.r#match.len()
                ),
            ));
        }
        if rule.left.len() > 4 {
            return Err((
                file.to_owned(),
                format!("rule[{r_idx}].left"),
                format!("left context length must be 0..=4, got {}", rule.left.len()),
            ));
        }
        if rule.right.len() > 4 {
            return Err((
                file.to_owned(),
                format!("rule[{r_idx}].right"),
                format!(
                    "right context length must be 0..=4, got {}",
                    rule.right.len()
                ),
            ));
        }
        let match_len = rule.r#match.len();
        for (m_idx, pat) in rule.r#match.iter().enumerate() {
            validate_pattern(
                pat,
                file,
                &format!("rule[{r_idx}].match[{m_idx}]"),
                match_len,
                sounds,
                letters,
            )?;
        }
        for (l_idx, pat) in rule.left.iter().enumerate() {
            validate_pattern(
                pat,
                file,
                &format!("rule[{r_idx}].left[{l_idx}]"),
                match_len,
                sounds,
                letters,
            )?;
        }
        for (rt_idx, pat) in rule.right.iter().enumerate() {
            validate_pattern(
                pat,
                file,
                &format!("rule[{r_idx}].right[{rt_idx}]"),
                match_len,
                sounds,
                letters,
            )?;
        }
        match &rule.action {
            RuleAction::Replace(rep) => validate_replacement(
                rep,
                file,
                &format!("rule[{r_idx}].action.replace"),
                sounds,
                letters,
            )?,
            RuleAction::InsertBefore(rep) => validate_replacement(
                rep,
                file,
                &format!("rule[{r_idx}].action.insert_before"),
                sounds,
                letters,
            )?,
            RuleAction::InsertAfter(rep) => validate_replacement(
                rep,
                file,
                &format!("rule[{r_idx}].action.insert_after"),
                sounds,
                letters,
            )?,
            RuleAction::Merge(_) => {
                if match_len < 2 {
                    return Err((
                        file.to_owned(),
                        format!("rule[{r_idx}].action.merge"),
                        "merge action requires at least 2 match patterns".to_owned(),
                    ));
                }
                for (m_idx, pat) in rule.r#match.iter().enumerate() {
                    if !pattern_requires_sound(pat, &rule.r#match, 0) {
                        return Err((
                            file.to_owned(),
                            format!("rule[{r_idx}].match[{m_idx}]"),
                            "merge action requires match patterns that only match sound segments"
                                .to_owned(),
                        ));
                    }
                }
            }
            RuleAction::Set(_) => {
                for (m_idx, pat) in rule.r#match.iter().enumerate() {
                    if !pattern_requires_sound(pat, &rule.r#match, 0) {
                        return Err((
                            file.to_owned(),
                            format!("rule[{r_idx}].match[{m_idx}]"),
                            "set action requires match patterns that only match sound segments"
                                .to_owned(),
                        ));
                    }
                }
            }
            RuleAction::Delete => {}
        }
        for (rd_idx, exp) in rule.read.iter().enumerate() {
            if exp.sounds.is_empty() {
                return Err((
                    file.to_owned(),
                    format!("rule[{r_idx}].read[{rd_idx}].sounds"),
                    "read expansion must contain at least one sound".to_owned(),
                ));
            }
            for (snd_idx, snd) in exp.sounds.iter().enumerate() {
                if !sounds.contains(snd.as_str()) {
                    return Err((
                        file.to_owned(),
                        format!("rule[{r_idx}].read[{rd_idx}].sounds[{snd_idx}]"),
                        format!("unknown sound '{snd}'"),
                    ));
                }
            }
        }
    }
    Ok(())
}

fn pattern_requires_sound(
    pat: &SegmentPattern,
    match_pats: &[SegmentPattern],
    depth: usize,
) -> bool {
    if depth > match_pats.len() {
        return false;
    }
    match pat {
        SegmentPattern::Boundary(_) => false,
        SegmentPattern::Spec(spec) => {
            if !spec.letter.is_empty() || !spec.boundary.is_empty() {
                return false;
            }
            let own_sound = !spec.sound.is_empty()
                || !spec.class.is_empty()
                || spec_has_features(
                    &spec.height,
                    &spec.backness,
                    &spec.round,
                    &spec.length,
                    &spec.nasal,
                    &spec.place,
                    &spec.manner,
                    &spec.voice,
                );
            let same_as_sound = spec.same_as.is_some_and(|idx| {
                match_pats
                    .get(usize::from(idx))
                    .is_some_and(|target| pattern_requires_sound(target, match_pats, depth + 1))
            });
            let any_of_sound = !spec.any_of.is_empty()
                && spec
                    .any_of
                    .iter()
                    .all(|sub| flat_pattern_requires_sound(sub, match_pats, depth));
            own_sound || same_as_sound || any_of_sound
        }
    }
}

fn flat_pattern_requires_sound(
    pat: &FlatSegmentPattern,
    match_pats: &[SegmentPattern],
    depth: usize,
) -> bool {
    match pat {
        FlatSegmentPattern::Boundary(_) => false,
        FlatSegmentPattern::Spec(spec) => {
            if !spec.letter.is_empty() || !spec.boundary.is_empty() {
                return false;
            }
            let own_sound = !spec.sound.is_empty()
                || !spec.class.is_empty()
                || spec_has_features(
                    &spec.height,
                    &spec.backness,
                    &spec.round,
                    &spec.length,
                    &spec.nasal,
                    &spec.place,
                    &spec.manner,
                    &spec.voice,
                );
            let same_as_sound = spec.same_as.is_some_and(|idx| {
                match_pats
                    .get(usize::from(idx))
                    .is_some_and(|target| pattern_requires_sound(target, match_pats, depth + 1))
            });
            own_sound || same_as_sound
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn spec_has_features<H, B, R, L, N, P, M, V>(
    height: &[H],
    backness: &[B],
    round: &[R],
    length: &[L],
    nasal: &[N],
    place: &[P],
    manner: &[M],
    voice: &[V],
) -> bool {
    !height.is_empty()
        || !backness.is_empty()
        || !round.is_empty()
        || !length.is_empty()
        || !nasal.is_empty()
        || !place.is_empty()
        || !manner.is_empty()
        || !voice.is_empty()
}

fn validate_pattern(
    pat: &SegmentPattern,
    file: &str,
    path: &str,
    match_len: usize,
    sounds: &BTreeSet<&str>,
    letters: Option<&BTreeSet<&str>>,
) -> Result<(), (String, String, String)> {
    match pat {
        SegmentPattern::Boundary(Boundary::Word | Boundary::Element) => Ok(()),
        SegmentPattern::Spec(spec) => {
            validate_flat_fields(
                &spec.sound,
                &spec.letter,
                spec.same_as,
                file,
                path,
                match_len,
                sounds,
                letters,
            )?;
            if spec.any_of.len() > MAX_ANY_OF_LEN {
                return Err((
                    file.to_owned(),
                    format!("{path}.any_of"),
                    format!(
                        "any_of length {} exceeds limit {MAX_ANY_OF_LEN}",
                        spec.any_of.len()
                    ),
                ));
            }
            for (idx, sub) in spec.any_of.iter().enumerate() {
                match sub {
                    FlatSegmentPattern::Boundary(Boundary::Word | Boundary::Element) => {}
                    FlatSegmentPattern::Spec(flat) => validate_flat_spec(
                        flat,
                        file,
                        &format!("{path}.any_of[{idx}]"),
                        match_len,
                        sounds,
                        letters,
                    )?,
                }
            }
            Ok(())
        }
    }
}

fn validate_flat_spec(
    flat: &FlatSegmentPatternSpec,
    file: &str,
    path: &str,
    match_len: usize,
    sounds: &BTreeSet<&str>,
    letters: Option<&BTreeSet<&str>>,
) -> Result<(), (String, String, String)> {
    validate_flat_fields(
        &flat.sound,
        &flat.letter,
        flat.same_as,
        file,
        path,
        match_len,
        sounds,
        letters,
    )
}

#[allow(clippy::too_many_arguments)]
fn validate_flat_fields(
    sound_list: &[String],
    letter_list: &[String],
    same_as: Option<u8>,
    file: &str,
    path: &str,
    match_len: usize,
    sounds: &BTreeSet<&str>,
    letters: Option<&BTreeSet<&str>>,
) -> Result<(), (String, String, String)> {
    for (idx, snd) in sound_list.iter().enumerate() {
        if !sounds.contains(snd.as_str()) {
            return Err((
                file.to_owned(),
                format!("{path}.sound[{idx}]"),
                format!("unknown sound '{snd}'"),
            ));
        }
    }
    if !letter_list.is_empty() {
        let letter_set = letters.ok_or_else(|| {
            (
                file.to_owned(),
                format!("{path}.letter"),
                "phonology rules cannot reference script letters".to_owned(),
            )
        })?;
        for (idx, lid) in letter_list.iter().enumerate() {
            if !letter_set.contains(lid.as_str()) {
                return Err((
                    file.to_owned(),
                    format!("{path}.letter[{idx}]"),
                    format!("unknown letter '{lid}'"),
                ));
            }
        }
    }
    if let Some(target_idx) = same_as
        && usize::from(target_idx) >= match_len
    {
        return Err((
            file.to_owned(),
            format!("{path}.same_as"),
            format!("same_as index {target_idx} out of range for match length {match_len}"),
        ));
    }
    Ok(())
}

fn validate_replacement(
    rep: &SegmentReplacement,
    file: &str,
    path: &str,
    sounds: &BTreeSet<&str>,
    letters: Option<&BTreeSet<&str>>,
) -> Result<(), (String, String, String)> {
    match rep {
        SegmentReplacement::Sounds(list) => {
            if list.is_empty() {
                return Err((
                    file.to_owned(),
                    format!("{path}.sounds"),
                    "replacement sounds cannot be empty".to_owned(),
                ));
            }
            for (idx, snd) in list.iter().enumerate() {
                if !is_boundary_str(snd) && !sounds.contains(snd.as_str()) {
                    return Err((
                        file.to_owned(),
                        format!("{path}.sounds[{idx}]"),
                        format!("unknown sound '{snd}'"),
                    ));
                }
            }
        }
        SegmentReplacement::Letters(list) => {
            let letter_set = letters.ok_or_else(|| {
                (
                    file.to_owned(),
                    format!("{path}.letters"),
                    "phonology rules cannot emit script letters".to_owned(),
                )
            })?;
            if list.is_empty() {
                return Err((
                    file.to_owned(),
                    format!("{path}.letters"),
                    "replacement letters cannot be empty".to_owned(),
                ));
            }
            for (idx, lid) in list.iter().enumerate() {
                if !letter_set.contains(lid.as_str()) {
                    return Err((
                        file.to_owned(),
                        format!("{path}.letters[{idx}]"),
                        format!("unknown letter '{lid}'"),
                    ));
                }
            }
        }
        SegmentReplacement::Separator(_) | SegmentReplacement::FromLetterTable(_) => {}
    }
    Ok(())
}

fn require_format_version(
    version: u32,
    file: &str,
    field: &str,
) -> Result<(), (String, String, String)> {
    if version != DATA_FORMAT_VERSION {
        return Err((
            file.to_owned(),
            field.to_owned(),
            format!("unsupported format_version {version} (expected {DATA_FORMAT_VERSION})"),
        ));
    }
    Ok(())
}

fn require_non_empty(value: &str, file: &str, field: &str) -> Result<(), (String, String, String)> {
    if value.is_empty() {
        return Err((
            file.to_owned(),
            field.to_owned(),
            "value must not be empty".to_owned(),
        ));
    }
    Ok(())
}

fn require_id_pattern(
    value: &str,
    file: &str,
    field: &str,
) -> Result<(), (String, String, String)> {
    let mut chars = value.chars();
    let valid = matches!(
        chars.next(),
        Some(c) if c.is_ascii_lowercase() || c.is_ascii_digit()
    ) && chars
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '_' || c == '-');
    if !valid {
        return Err((
            file.to_owned(),
            field.to_owned(),
            format!("expected identifier matching ^[a-z0-9][a-z0-9._-]*$, got '{value}'"),
        ));
    }
    Ok(())
}

fn require_single_scalar(
    value: &str,
    file: &str,
    field: &str,
) -> Result<(), (String, String, String)> {
    if value.chars().count() != 1 {
        return Err((
            file.to_owned(),
            field.to_owned(),
            format!(
                "expected exactly 1 Unicode scalar value, got {} ('{value}')",
                value.chars().count()
            ),
        ));
    }
    Ok(())
}

fn require_nfc(value: &str, file: &str, field: &str) -> Result<(), (String, String, String)> {
    if !is_nfc(value) {
        return Err((
            file.to_owned(),
            field.to_owned(),
            format!("string '{value}' is not in Unicode NFC form"),
        ));
    }
    Ok(())
}

fn require_semver(value: &str, file: &str, field: &str) -> Result<(), (String, String, String)> {
    let mut parts = value.split('.');
    let valid = matches!(
        (parts.next(), parts.next(), parts.next(), parts.next()),
        (Some(a), Some(b), Some(c), None)
            if !a.is_empty()
                && !b.is_empty()
                && !c.is_empty()
                && a.bytes().all(|x| x.is_ascii_digit())
                && b.bytes().all(|x| x.is_ascii_digit())
                && c.bytes().all(|x| x.is_ascii_digit())
    );
    if !valid {
        return Err((
            file.to_owned(),
            field.to_owned(),
            format!("expected semver major.minor.patch, got '{value}'"),
        ));
    }
    Ok(())
}

fn is_valid_content_version(value: &str) -> bool {
    let mut parts = value.split('.');
    let (Some(year), Some(month), Some(counter), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    let year_ok = year.len() == 4 && year.bytes().all(|b| b.is_ascii_digit());
    let month_ok = month.len() == 2
        && month.bytes().all(|b| b.is_ascii_digit())
        && matches!(month.parse::<u8>(), Ok(1..=12));
    let counter_ok = !counter.is_empty()
        && !counter.starts_with('0')
        && counter.bytes().all(|b| b.is_ascii_digit());
    year_ok && month_ok && counter_ok
}

fn is_boundary_str(s: &str) -> bool {
    s == "#" || s == "+"
}
