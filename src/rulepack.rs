//! Binary rule pack codec (`WURDARP\0`) and structural integrity checks.
//!
//! Layout (little-endian integers):
//! - `magic`: 8 bytes (`b"WURDARP\0"`)
//! - `format_major`: `u16`
//! - `format_minor`: `u16`
//! - `content_version_len`: `u16`
//! - `content_version`: UTF-8 bytes
//! - `payload_sha256`: 32 bytes
//! - `payload_len`: `u32`
//! - `payload`: `postcard`-encoded `RulePackPayload`

use std::collections::{BTreeMap, BTreeSet};

use sha2::{Digest, Sha256};

use crate::error::AlphabetError;
use crate::model::{Boundary, RuleAction, RulePackPayload, SegmentPattern, SegmentReplacement};

/// Magic bytes identifying a Wurda Alphabet rule pack.
pub const RULE_PACK_MAGIC: &[u8; 8] = b"WURDARP\0";

/// Current supported binary rule pack major version.
pub const RULE_PACK_FORMAT_MAJOR: u16 = 1;

/// Current binary rule pack minor version.
pub const RULE_PACK_FORMAT_MINOR: u16 = 0;

/// Maximum allowed byte length of `content_version`.
const MAX_CONTENT_VERSION_LEN: usize = 64;

/// Decoded rule pack header and payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedRulePack {
    pub format_major: u16,
    pub format_minor: u16,
    pub content_version: String,
    pub payload: RulePackPayload,
}

/// Encodes a validated payload into the `WURDARP\0` binary rule pack format.
pub fn encode_rule_pack(
    content_version: &str,
    payload: &RulePackPayload,
) -> Result<Vec<u8>, AlphabetError> {
    if content_version.is_empty() || content_version.len() > MAX_CONTENT_VERSION_LEN {
        return Err(AlphabetError::RulePack {
            detail: format!(
                "content_version: length must be 1..={MAX_CONTENT_VERSION_LEN}, got {}",
                content_version.len()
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

    let expected_hash = read_exact(bytes, &mut cursor, 32, "payload_sha256")?;
    let payload_len = read_u32(bytes, &mut cursor, "payload_len")? as usize;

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

    let payload: RulePackPayload =
        postcard::from_bytes(payload_bytes).map_err(|err| AlphabetError::RulePack {
            detail: format!("payload: postcard decode failure: {err}"),
        })?;

    if let Err((field, detail)) = validate_payload_integrity(&payload) {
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

/// Checks uniqueness of IDs and cross-file referential integrity inside a payload.
///
/// On failure, returns `Err((offending_field_path, message))`.
pub fn validate_payload_integrity(payload: &RulePackPayload) -> Result<(), (String, String)> {
    let sources = collect_unique_ids(
        payload.sources.iter().map(|s| s.id.as_str()),
        "sources",
        "source",
    )?;
    let bases = collect_unique_ids(
        payload.bases.iter().map(|b| b.id.as_str()),
        "bases",
        "basis",
    )?;
    for (idx, basis) in payload.bases.iter().enumerate() {
        for (s_idx, src) in basis.sources.iter().enumerate() {
            if !sources.contains(src.as_str()) {
                return Err((
                    format!("basis[{idx}].sources[{s_idx}]"),
                    format!("unknown source '{src}'"),
                ));
            }
        }
    }

    let sounds = collect_unique_ids(
        payload.sounds.iter().map(|s| s.id.as_str()),
        "sounds",
        "sound",
    )?;

    let mut script_letters: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (s_idx, script) in payload.scripts.iter().enumerate() {
        if script_letters.contains_key(script.id.as_str()) {
            return Err((
                format!("scripts[{s_idx}].id"),
                format!("duplicate script id '{}'", script.id),
            ));
        }
        let mut letters = BTreeSet::new();
        for (l_idx, letter) in script.letter.iter().enumerate() {
            if !letters.insert(letter.id.as_str()) {
                return Err((
                    format!("scripts[{s_idx}].letter[{l_idx}].id"),
                    format!(
                        "duplicate letter id '{}' in script '{}'",
                        letter.id, script.id
                    ),
                ));
            }
            for (snd_idx, snd) in letter.sounds.iter().enumerate() {
                if !sounds.contains(snd.as_str()) {
                    return Err((
                        format!("scripts[{s_idx}].letter[{l_idx}].sounds[{snd_idx}]"),
                        format!("unknown sound '{snd}'"),
                    ));
                }
            }
            for (n_idx, name) in letter.names.iter().enumerate() {
                if !sources.contains(name.source.as_str()) {
                    return Err((
                        format!("scripts[{s_idx}].letter[{l_idx}].names[{n_idx}].source"),
                        format!("unknown source '{}'", name.source),
                    ));
                }
            }
            for (v_idx, var) in letter.variants.iter().enumerate() {
                if let Some(src) = &var.source
                    && !sources.contains(src.as_str())
                {
                    return Err((
                        format!("scripts[{s_idx}].letter[{l_idx}].variants[{v_idx}].source"),
                        format!("unknown source '{src}'"),
                    ));
                }
            }
        }
        for (order_name, order_ids) in &script.row_orders {
            for (o_idx, lid) in order_ids.iter().enumerate() {
                if !letters.contains(lid.as_str()) {
                    return Err((
                        format!("scripts[{s_idx}].row_orders.{order_name}[{o_idx}]"),
                        format!("unknown letter '{lid}' in script '{}'", script.id),
                    ));
                }
            }
        }
        script_letters.insert(script.id.as_str(), letters);
    }

    let mut phon_ids = BTreeSet::new();
    for (p_idx, phon) in payload.phonology.iter().enumerate() {
        if !phon_ids.insert(phon.id.as_str()) {
            return Err((
                format!("phonology[{p_idx}].id"),
                format!("duplicate phonology profile id '{}'", phon.id),
            ));
        }
        for (s_idx, src) in phon.sources.iter().enumerate() {
            if !sources.contains(src.as_str()) {
                return Err((
                    format!("phonology[{p_idx}].sources[{s_idx}]"),
                    format!("unknown source '{src}'"),
                ));
            }
        }
        for (seg_idx, seg) in phon.segment.iter().enumerate() {
            if !is_boundary_str(&seg.sound) && !sounds.contains(seg.sound.as_str()) {
                return Err((
                    format!("phonology[{p_idx}].segment[{seg_idx}].sound"),
                    format!("unknown sound '{}'", seg.sound),
                ));
            }
        }
        validate_rules(
            &phon.rule,
            &format!("phonology[{p_idx}]"),
            &sources,
            &sounds,
            None,
        )?;
    }

    let mut ortho_ids = BTreeSet::new();
    for (o_idx, ortho) in payload.orthography.iter().enumerate() {
        if !ortho_ids.insert(ortho.id.as_str()) {
            return Err((
                format!("orthography[{o_idx}].id"),
                format!("duplicate orthography profile id '{}'", ortho.id),
            ));
        }
        if ortho.period.from > ortho.period.to {
            return Err((
                format!("orthography[{o_idx}].period"),
                format!(
                    "period.from ({}) exceeds period.to ({})",
                    ortho.period.from, ortho.period.to
                ),
            ));
        }
        let letters = script_letters.get(ortho.script.as_str()).ok_or_else(|| {
            (
                format!("orthography[{o_idx}].script"),
                format!("unknown script '{}'", ortho.script),
            )
        })?;
        for (s_idx, src) in ortho.sources.iter().enumerate() {
            if !sources.contains(src.as_str()) {
                return Err((
                    format!("orthography[{o_idx}].sources[{s_idx}]"),
                    format!("unknown source '{src}'"),
                ));
            }
        }
        validate_rules(
            &ortho.rule,
            &format!("orthography[{o_idx}]"),
            &sources,
            &sounds,
            Some(letters),
        )?;
    }

    let mut translit_ids = BTreeSet::new();
    for (t_idx, tr) in payload.transliteration.iter().enumerate() {
        if !translit_ids.insert(tr.id.as_str()) {
            return Err((
                format!("transliteration[{t_idx}].id"),
                format!("duplicate transliteration profile id '{}'", tr.id),
            ));
        }
        let letters = script_letters.get(tr.script.as_str()).ok_or_else(|| {
            (
                format!("transliteration[{t_idx}].script"),
                format!("unknown script '{}'", tr.script),
            )
        })?;
        for (m_idx, m) in tr.mapping.iter().enumerate() {
            if !letters.contains(m.letter.as_str()) {
                return Err((
                    format!("transliteration[{t_idx}].mapping[{m_idx}].letter"),
                    format!("unknown letter '{}' in script '{}'", m.letter, tr.script),
                ));
            }
        }
    }

    let mut pairing_ids = BTreeSet::new();
    for (idx, pairing) in payload.pairings.iter().enumerate() {
        if !pairing_ids.insert(pairing.id.as_str()) {
            return Err((
                format!("pairing[{idx}].id"),
                format!("duplicate pairing id '{}'", pairing.id),
            ));
        }
        if !phon_ids.contains(pairing.phonology.as_str()) {
            return Err((
                format!("pairing[{idx}].phonology"),
                format!("unknown phonology profile '{}'", pairing.phonology),
            ));
        }
        if !ortho_ids.contains(pairing.orthography.as_str()) {
            return Err((
                format!("pairing[{idx}].orthography"),
                format!("unknown orthography profile '{}'", pairing.orthography),
            ));
        }
        if !translit_ids.contains(pairing.transliteration.as_str()) {
            return Err((
                format!("pairing[{idx}].transliteration"),
                format!(
                    "unknown transliteration profile '{}'",
                    pairing.transliteration
                ),
            ));
        }
        if !bases.contains(pairing.basis.text_id.as_str()) {
            return Err((
                format!("pairing[{idx}].basis.text_id"),
                format!("unknown basis text_id '{}'", pairing.basis.text_id),
            ));
        }
    }

    Ok(())
}

fn collect_unique_ids<'a>(
    ids: impl Iterator<Item = &'a str>,
    section: &str,
    item_name: &str,
) -> Result<BTreeSet<&'a str>, (String, String)> {
    let mut set = BTreeSet::new();
    for (idx, id) in ids.enumerate() {
        if !set.insert(id) {
            return Err((
                format!("{section}.{item_name}[{idx}].id"),
                format!("duplicate {item_name} id '{id}'"),
            ));
        }
    }
    Ok(set)
}

fn validate_rules(
    rules: &[crate::model::RuleDef],
    prefix: &str,
    sources: &BTreeSet<&str>,
    sounds: &BTreeSet<&str>,
    letters: Option<&BTreeSet<&str>>,
) -> Result<(), (String, String)> {
    let mut rule_ids = BTreeSet::new();
    for (r_idx, rule) in rules.iter().enumerate() {
        if !rule_ids.insert(rule.id.as_str()) {
            return Err((
                format!("{prefix}.rule[{r_idx}].id"),
                format!("duplicate rule id '{}'", rule.id),
            ));
        }
        for (s_idx, src) in rule.sources.iter().enumerate() {
            if !sources.contains(src.as_str()) {
                return Err((
                    format!("{prefix}.rule[{r_idx}].sources[{s_idx}]"),
                    format!("unknown source '{src}'"),
                ));
            }
        }
        for (m_idx, pat) in rule.r#match.iter().enumerate() {
            validate_pattern(
                pat,
                &format!("{prefix}.rule[{r_idx}].match[{m_idx}]"),
                sounds,
                letters,
            )?;
        }
        for (l_idx, pat) in rule.left.iter().enumerate() {
            validate_pattern(
                pat,
                &format!("{prefix}.rule[{r_idx}].left[{l_idx}]"),
                sounds,
                letters,
            )?;
        }
        for (rt_idx, pat) in rule.right.iter().enumerate() {
            validate_pattern(
                pat,
                &format!("{prefix}.rule[{r_idx}].right[{rt_idx}]"),
                sounds,
                letters,
            )?;
        }
        match &rule.action {
            RuleAction::Replace(rep) => {
                validate_replacement(
                    rep,
                    &format!("{prefix}.rule[{r_idx}].action.replace"),
                    sounds,
                    letters,
                )?;
            }
            RuleAction::InsertBefore(rep) => {
                validate_replacement(
                    rep,
                    &format!("{prefix}.rule[{r_idx}].action.insert_before"),
                    sounds,
                    letters,
                )?;
            }
            RuleAction::InsertAfter(rep) => {
                validate_replacement(
                    rep,
                    &format!("{prefix}.rule[{r_idx}].action.insert_after"),
                    sounds,
                    letters,
                )?;
            }
            RuleAction::Delete | RuleAction::Set(_) => {}
        }
    }
    Ok(())
}

fn validate_pattern(
    pat: &SegmentPattern,
    path: &str,
    sounds: &BTreeSet<&str>,
    letters: Option<&BTreeSet<&str>>,
) -> Result<(), (String, String)> {
    match pat {
        SegmentPattern::Boundary(Boundary::Word | Boundary::Element) => Ok(()),
        SegmentPattern::Spec(spec) => {
            for (idx, snd) in spec.sound.iter().enumerate() {
                if !sounds.contains(snd.as_str()) {
                    return Err((
                        format!("{path}.sound[{idx}]"),
                        format!("unknown sound '{snd}'"),
                    ));
                }
            }
            if let Some(letter_set) = letters {
                for (idx, lid) in spec.letter.iter().enumerate() {
                    if !letter_set.contains(lid.as_str()) {
                        return Err((
                            format!("{path}.letter[{idx}]"),
                            format!("unknown letter '{lid}'"),
                        ));
                    }
                }
            }
            for (idx, sub) in spec.any_of.iter().enumerate() {
                validate_pattern(sub, &format!("{path}.any_of[{idx}]"), sounds, letters)?;
            }
            Ok(())
        }
    }
}

fn validate_replacement(
    rep: &SegmentReplacement,
    path: &str,
    sounds: &BTreeSet<&str>,
    letters: Option<&BTreeSet<&str>>,
) -> Result<(), (String, String)> {
    match rep {
        SegmentReplacement::Sounds(list) => {
            for (idx, snd) in list.iter().enumerate() {
                if !is_boundary_str(snd) && !sounds.contains(snd.as_str()) {
                    return Err((
                        format!("{path}.sounds[{idx}]"),
                        format!("unknown sound '{snd}'"),
                    ));
                }
            }
        }
        SegmentReplacement::Letters(list) => {
            if let Some(letter_set) = letters {
                for (idx, lid) in list.iter().enumerate() {
                    if !letter_set.contains(lid.as_str()) {
                        return Err((
                            format!("{path}.letters[{idx}]"),
                            format!("unknown letter '{lid}'"),
                        ));
                    }
                }
            }
        }
        SegmentReplacement::Separator(_) | SegmentReplacement::FromLetterTable(_) => {}
    }
    Ok(())
}

fn is_boundary_str(s: &str) -> bool {
    s == "#" || s == "+"
}
