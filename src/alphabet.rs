//! Core immutable `Alphabet` handle and runtime rule pack loader.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use crate::error::AlphabetError;
use crate::model::{
    Basis, BasisDef, OrthographyProfile, PairingInfo, PhonologyProfile, ProfileRef,
    RulePackPayload, ScriptInfo, SoundDef, SourceDef, TranslitProfile,
};
use crate::rulepack::decode_rule_pack;

/// Embedded compiled `WURDARP\0` rule pack bytes included at build time.
pub const BUILTIN_RULE_PACK: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/builtin.wurda-rp"));

static BUILTIN_ALPHABET: OnceLock<Alphabet> = OnceLock::new();

/// Immutable, thread-safe Alphabet engine loaded from a verified rule pack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alphabet {
    format_major: u16,
    format_minor: u16,
    content_version: String,
    payload: RulePackPayload,
    scripts: Vec<ScriptInfo>,
    pairings: Vec<PairingInfo>,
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

        let phon_versions: BTreeMap<&str, &str> = payload
            .phonology
            .iter()
            .map(|p| (p.id.as_str(), p.version.as_str()))
            .collect();
        let ortho_versions: BTreeMap<&str, &str> = payload
            .orthography
            .iter()
            .map(|o| (o.id.as_str(), o.version.as_str()))
            .collect();
        let translit_versions: BTreeMap<&str, &str> = payload
            .transliteration
            .iter()
            .map(|t| (t.id.as_str(), t.version.as_str()))
            .collect();
        let basis_texts: BTreeMap<&str, &str> = payload
            .bases
            .iter()
            .map(|b| (b.id.as_str(), b.text.as_str()))
            .collect();

        let scripts = payload
            .scripts
            .iter()
            .map(|s| ScriptInfo {
                id: s.id.clone(),
                name: s.name.clone(),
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

        Ok(Self {
            format_major: decoded.format_major,
            format_minor: decoded.format_minor,
            content_version: decoded.content_version,
            payload,
            scripts,
            pairings,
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

    /// Returns the full decoded payload.
    pub const fn payload(&self) -> &RulePackPayload {
        &self.payload
    }
}
