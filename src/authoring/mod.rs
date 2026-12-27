//! Authoring tools: TOML parsing, JSON Schema validation, and rule pack compilation.
//!
//! This module is gated behind the `authoring` feature (and also used by
//! `build.rs` at compile time) so TOML and JSON Schema dependencies never enter
//! runtime application binaries.

use std::fmt;
use std::path::Path;

use jsonschema::{ValidationError, error::ValidationErrorKind};
use serde::Deserialize;

use crate::error::AlphabetError;
use crate::model::{
    BasisFile, Boundary, FlatSegmentPattern, FlatSegmentPatternSpec, Manner, NormaliseConfig,
    OrthographyDirection, OrthographyProfile, PackMetadataFile, PairingsFile, PeriodRange,
    PhonologyProfile, Place, ReadExpansion, RuleAction, RuleCheck, RuleDef, RuleMode,
    RulePackPayload, RuleStage, RuleStatus, RuneLinkDef, RuneLinksFile, ScriptFile, SegmentLength,
    SegmentMapping, SegmentPattern, SegmentPatternSpec, SoundClass, SoundsFile, SourcesFile,
    TranslitProfile, VowelBackness, VowelHeight, YesNo,
};
use crate::rulepack::{IndexedItem, IndexedPayload, validate_indexed_payload};

const SCHEMA_PACK: &str = include_str!("../../schemas/pack.schema.json");
const SCHEMA_SOURCES: &str = include_str!("../../schemas/sources.schema.json");
const SCHEMA_BASIS: &str = include_str!("../../schemas/basis.schema.json");
const SCHEMA_SOUNDS: &str = include_str!("../../schemas/sounds.schema.json");
const SCHEMA_SCRIPT: &str = include_str!("../../schemas/script.schema.json");
const SCHEMA_PHONOLOGY: &str = include_str!("../../schemas/phonology.schema.json");
const SCHEMA_ORTHOGRAPHY: &str = include_str!("../../schemas/orthography.schema.json");
const SCHEMA_TRANSLIT: &str = include_str!("../../schemas/translit.schema.json");
const SCHEMA_PAIRINGS: &str = include_str!("../../schemas/pairings.schema.json");
const SCHEMA_RUNE_LINKS: &str = include_str!("../../schemas/rune-links.schema.json");

/// Kind of authoring data file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    /// Built-in pack metadata (`pack.toml`).
    Pack,
    /// Bibliographic and corpus sources (`sources.toml`).
    Sources,
    /// Basis explanations (`basis.toml`).
    Basis,
    /// Shared sound inventory (`sounds.toml`).
    Sounds,
    /// Script definition (`scripts/*.toml`).
    Script,
    /// Phonology profile (`phonology/*.toml`).
    Phonology,
    /// Orthography profile (`orthography/*.toml`).
    Orthography,
    /// Transliteration profile (`translit/*.toml`).
    Translit,
    /// Language-to-script pairings (`pairings.toml`).
    Pairings,
    /// Cross-alphabet rune links (`rune-links.toml`).
    RuneLinks,
}

impl FileKind {
    fn schema_str(self) -> &'static str {
        match self {
            Self::Pack => SCHEMA_PACK,
            Self::Sources => SCHEMA_SOURCES,
            Self::Basis => SCHEMA_BASIS,
            Self::Sounds => SCHEMA_SOUNDS,
            Self::Script => SCHEMA_SCRIPT,
            Self::Phonology => SCHEMA_PHONOLOGY,
            Self::Orthography => SCHEMA_ORTHOGRAPHY,
            Self::Translit => SCHEMA_TRANSLIT,
            Self::Pairings => SCHEMA_PAIRINGS,
            Self::RuneLinks => SCHEMA_RUNE_LINKS,
        }
    }
}

/// Classification of an authoring or compilation failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthoringErrorKind {
    /// Input failed TOML syntax or typed deserialization.
    TomlParse,
    /// Input failed JSON Schema validation.
    SchemaValidation,
    /// Input failed cross-file referential integrity, uniqueness, or NFC checks.
    Integrity,
    /// Reading authoring inputs from disk failed.
    Io,
    /// Encoding the compiled rule pack failed.
    RulePack,
}

/// Error returned by schema validation, TOML loading, or rule pack compilation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthoringError {
    /// Category of the failure.
    pub kind: AuthoringErrorKind,
    /// Input file name where the failure occurred.
    pub file: String,
    /// Offending field or JSON pointer path.
    pub field: String,
    /// Human-readable error message.
    pub message: String,
}

impl AuthoringError {
    fn new(
        kind: AuthoringErrorKind,
        file: impl Into<String>,
        field: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            file: file.into(),
            field: field.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for AuthoringError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:?} in '{}' at field '{}': {}",
            self.kind, self.file, self.field, self.message
        )
    }
}

impl std::error::Error for AuthoringError {}

/// In-memory collection of TOML sources for compiling a rule pack without disk I/O.
pub struct AuthoringInputs<'a> {
    /// `(file_name, content)` for `sources.toml`.
    pub sources: (&'a str, &'a str),
    /// `(file_name, content)` for `basis.toml`.
    pub basis: (&'a str, &'a str),
    /// `(file_name, content)` for `sounds.toml`.
    pub sounds: (&'a str, &'a str),
    /// `(file_name, content)` for `pairings.toml`.
    pub pairings: (&'a str, &'a str),
    /// Slice of `(file_name, content)` pairs for `scripts/*.toml`.
    pub scripts: &'a [(&'a str, &'a str)],
    /// Slice of `(file_name, content)` pairs for `phonology/*.toml`.
    pub phonology: &'a [(&'a str, &'a str)],
    /// Slice of `(file_name, content)` pairs for `orthography/*.toml`.
    pub orthography: &'a [(&'a str, &'a str)],
    /// Slice of `(file_name, content)` pairs for `translit/*.toml`.
    pub transliteration: &'a [(&'a str, &'a str)],
}

/// Encodes a validated payload into the `WURDARP\0` binary rule pack format.
pub fn encode_rule_pack(
    content_version: &str,
    payload: &RulePackPayload,
) -> Result<Vec<u8>, AlphabetError> {
    crate::rulepack::encode_rule_pack(content_version, payload)
}

/// Validates TOML text against the JSON Schema for `kind`.
pub fn validate_toml_against_schema(
    kind: FileKind,
    file_name: &str,
    toml_src: &str,
) -> Result<serde_json::Value, AuthoringError> {
    let toml_val: toml::Value = toml::from_str(toml_src).map_err(|err| {
        AuthoringError::new(
            AuthoringErrorKind::TomlParse,
            file_name,
            "toml",
            err.message().to_string(),
        )
    })?;
    let json_val = serde_json::to_value(&toml_val).map_err(|err| {
        AuthoringError::new(
            AuthoringErrorKind::TomlParse,
            file_name,
            "toml",
            err.to_string(),
        )
    })?;

    let schema_val: serde_json::Value = serde_json::from_str(kind.schema_str()).map_err(|err| {
        AuthoringError::new(
            AuthoringErrorKind::SchemaValidation,
            file_name,
            "<schema>",
            format!("internal schema parse error: {err}"),
        )
    })?;
    let compiled = jsonschema::draft202012::new(&schema_val).map_err(|err| {
        AuthoringError::new(
            AuthoringErrorKind::SchemaValidation,
            file_name,
            "<schema>",
            format!("internal schema compile error: {err}"),
        )
    })?;

    if let Err(err) = compiled.validate(&json_val) {
        let field = format_error_field(&err);
        return Err(AuthoringError::new(
            AuthoringErrorKind::SchemaValidation,
            file_name,
            field,
            err.to_string(),
        ));
    }

    Ok(json_val)
}

fn format_error_field(err: &ValidationError<'_>) -> String {
    let mut parts: Vec<String> = err
        .instance_path()
        .as_str()
        .split('/')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();

    match err.kind() {
        ValidationErrorKind::Required { property } => {
            if let Some(name) = property.as_str() {
                parts.push(name.to_owned());
            }
        }
        ValidationErrorKind::AdditionalProperties { unexpected } => {
            if let Some(first) = unexpected.first() {
                parts.push(first.clone());
            }
        }
        _ => {}
    }

    if parts.is_empty() {
        "root".to_owned()
    } else {
        parts.join(".")
    }
}

/// Parses and validates `pack.toml`.
pub fn parse_pack(file_name: &str, toml_src: &str) -> Result<PackMetadataFile, AuthoringError> {
    validate_toml_against_schema(FileKind::Pack, file_name, toml_src)?;
    parse_typed(file_name, toml_src)
}

/// Parses and validates `sources.toml`.
pub fn parse_sources(file_name: &str, toml_src: &str) -> Result<SourcesFile, AuthoringError> {
    validate_toml_against_schema(FileKind::Sources, file_name, toml_src)?;
    parse_typed(file_name, toml_src)
}

/// Parses and validates `basis.toml`.
pub fn parse_basis(file_name: &str, toml_src: &str) -> Result<BasisFile, AuthoringError> {
    validate_toml_against_schema(FileKind::Basis, file_name, toml_src)?;
    parse_typed(file_name, toml_src)
}

/// Parses and validates `sounds.toml`.
pub fn parse_sounds(file_name: &str, toml_src: &str) -> Result<SoundsFile, AuthoringError> {
    validate_toml_against_schema(FileKind::Sounds, file_name, toml_src)?;
    parse_typed(file_name, toml_src)
}

/// Parses and validates a `scripts/*.toml` file.
pub fn parse_script(file_name: &str, toml_src: &str) -> Result<ScriptFile, AuthoringError> {
    validate_toml_against_schema(FileKind::Script, file_name, toml_src)?;
    parse_typed(file_name, toml_src)
}

/// Parses and validates a `phonology/*.toml` file.
pub fn parse_phonology(
    file_name: &str,
    toml_src: &str,
) -> Result<PhonologyProfile, AuthoringError> {
    validate_toml_against_schema(FileKind::Phonology, file_name, toml_src)?;
    let raw: TomlPhonologyFile = parse_typed(file_name, toml_src)?;
    Ok(PhonologyProfile {
        format_version: raw.format_version,
        id: raw.id,
        version: raw.version,
        language: raw.language,
        notation: raw.notation,
        sources: raw.sources,
        normalise: raw.normalise,
        segment: raw.segment,
        rule: raw
            .rule
            .into_iter()
            .map(TomlRuleDef::into_canonical)
            .collect(),
    })
}

/// Parses and validates an `orthography/*.toml` file.
pub fn parse_orthography(
    file_name: &str,
    toml_src: &str,
) -> Result<OrthographyProfile, AuthoringError> {
    validate_toml_against_schema(FileKind::Orthography, file_name, toml_src)?;
    let raw: TomlOrthographyFile = parse_typed(file_name, toml_src)?;
    Ok(OrthographyProfile {
        format_version: raw.format_version,
        id: raw.id,
        key_family: raw.key_family,
        version: raw.version,
        script: raw.script,
        period: raw.period,
        sources: raw.sources,
        direction: raw.direction,
        rule: raw
            .rule
            .into_iter()
            .map(TomlRuleDef::into_canonical)
            .collect(),
    })
}

/// Parses and validates a `translit/*.toml` file.
pub fn parse_translit(file_name: &str, toml_src: &str) -> Result<TranslitProfile, AuthoringError> {
    validate_toml_against_schema(FileKind::Translit, file_name, toml_src)?;
    parse_typed(file_name, toml_src)
}

/// Parses and validates `pairings.toml`.
pub fn parse_pairings(file_name: &str, toml_src: &str) -> Result<PairingsFile, AuthoringError> {
    validate_toml_against_schema(FileKind::Pairings, file_name, toml_src)?;
    parse_typed(file_name, toml_src)
}

/// Parses and validates `rune-links.toml`.
pub fn parse_rune_links(file_name: &str, toml_src: &str) -> Result<RuneLinksFile, AuthoringError> {
    validate_toml_against_schema(FileKind::RuneLinks, file_name, toml_src)?;
    parse_typed(file_name, toml_src)
}

fn parse_typed<T: for<'de> Deserialize<'de>>(
    file_name: &str,
    toml_src: &str,
) -> Result<T, AuthoringError> {
    toml::from_str(toml_src).map_err(|err| {
        AuthoringError::new(
            AuthoringErrorKind::TomlParse,
            file_name,
            "toml",
            err.message().to_string(),
        )
    })
}

/// Compiles in-memory TOML data files into a `WURDARP\0` binary rule pack.
pub fn compile_rule_pack_from_inputs(
    content_version: &str,
    inputs: &AuthoringInputs<'_>,
) -> Result<Vec<u8>, AuthoringError> {
    compile_rule_pack_from_inputs_with_links(content_version, inputs, None)
}

/// Validates and compiles in-memory TOML data files plus optional `rune-links.toml`.
pub fn compile_rule_pack_from_inputs_with_links(
    content_version: &str,
    inputs: &AuthoringInputs<'_>,
    rune_links_input: Option<(&str, &str)>,
) -> Result<Vec<u8>, AuthoringError> {
    let sources_file = parse_sources(inputs.sources.0, inputs.sources.1)?;
    let basis_file = parse_basis(inputs.basis.0, inputs.basis.1)?;
    let sounds_file = parse_sounds(inputs.sounds.0, inputs.sounds.1)?;
    let pairings_file = parse_pairings(inputs.pairings.0, inputs.pairings.1)?;
    let (rune_links_file_name, rune_links_list) = match rune_links_input {
        Some((name, src)) => (name, parse_rune_links(name, src)?.link),
        None => ("rune-links.toml", Vec::new()),
    };

    let mut scripts_with_names = Vec::with_capacity(inputs.scripts.len());
    for (name, src) in inputs.scripts {
        scripts_with_names.push((*name, parse_script(name, src)?));
    }

    let mut phonology_with_names = Vec::with_capacity(inputs.phonology.len());
    for (name, src) in inputs.phonology {
        phonology_with_names.push((*name, parse_phonology(name, src)?));
    }

    let mut orthography_with_names = Vec::with_capacity(inputs.orthography.len());
    for (name, src) in inputs.orthography {
        orthography_with_names.push((*name, parse_orthography(name, src)?));
    }

    let mut translit_with_names = Vec::with_capacity(inputs.transliteration.len());
    for (name, src) in inputs.transliteration {
        translit_with_names.push((*name, parse_translit(name, src)?));
    }

    // Validate before sorting so errors report the original TOML file and array index.
    let idx_sources: Vec<IndexedItem<'_, _>> = sources_file
        .source
        .iter()
        .enumerate()
        .map(|(index, item)| IndexedItem {
            file: inputs.sources.0,
            index,
            item,
        })
        .collect();
    let idx_bases: Vec<IndexedItem<'_, _>> = basis_file
        .basis
        .iter()
        .enumerate()
        .map(|(index, item)| IndexedItem {
            file: inputs.basis.0,
            index,
            item,
        })
        .collect();
    let idx_sounds: Vec<IndexedItem<'_, _>> = sounds_file
        .sound
        .iter()
        .enumerate()
        .map(|(index, item)| IndexedItem {
            file: inputs.sounds.0,
            index,
            item,
        })
        .collect();
    let idx_pairings: Vec<IndexedItem<'_, _>> = pairings_file
        .pairing
        .iter()
        .enumerate()
        .map(|(index, item)| IndexedItem {
            file: inputs.pairings.0,
            index,
            item,
        })
        .collect();
    let idx_scripts: Vec<IndexedItem<'_, _>> = scripts_with_names
        .iter()
        .enumerate()
        .map(|(index, (file, item))| IndexedItem { file, index, item })
        .collect();
    let idx_phonology: Vec<IndexedItem<'_, _>> = phonology_with_names
        .iter()
        .enumerate()
        .map(|(index, (file, item))| IndexedItem { file, index, item })
        .collect();
    let idx_orthography: Vec<IndexedItem<'_, _>> = orthography_with_names
        .iter()
        .enumerate()
        .map(|(index, (file, item))| IndexedItem { file, index, item })
        .collect();
    let idx_translit: Vec<IndexedItem<'_, _>> = translit_with_names
        .iter()
        .enumerate()
        .map(|(index, (file, item))| IndexedItem { file, index, item })
        .collect();
    let idx_rune_links: Vec<IndexedItem<'_, RuneLinkDef>> = rune_links_list
        .iter()
        .enumerate()
        .map(|(index, item)| IndexedItem {
            file: rune_links_file_name,
            index,
            item,
        })
        .collect();

    if let Err((file, field, message)) = validate_indexed_payload(&IndexedPayload {
        sources: &idx_sources,
        bases: &idx_bases,
        sounds: &idx_sounds,
        scripts: &idx_scripts,
        phonology: &idx_phonology,
        orthography: &idx_orthography,
        transliteration: &idx_translit,
        pairings: &idx_pairings,
        rune_links: &idx_rune_links,
    }) {
        return Err(AuthoringError::new(
            AuthoringErrorKind::Integrity,
            file,
            field,
            message,
        ));
    }

    let mut scripts: Vec<ScriptFile> = scripts_with_names.into_iter().map(|(_, s)| s).collect();
    // Scripts and pairings keep the order of `pairings.toml`. Callers take the first pairing of a
    // language as its default, and bare runes are read in the first script that has them all, so
    // the order is a choice made in the data and must not depend on the spelling of an id.
    let script_rank = |id: &str| {
        pairings_file
            .pairing
            .iter()
            .position(|p| {
                orthography_with_names
                    .iter()
                    .any(|(_, o)| o.id == p.orthography && o.script == id)
            })
            .unwrap_or(usize::MAX)
    };
    scripts.sort_by_cached_key(|s| (script_rank(&s.id), s.id.clone()));

    let mut phonology: Vec<PhonologyProfile> =
        phonology_with_names.into_iter().map(|(_, p)| p).collect();
    phonology.sort_by(|a, b| a.id.cmp(&b.id));

    let mut orthography: Vec<OrthographyProfile> =
        orthography_with_names.into_iter().map(|(_, o)| o).collect();
    orthography.sort_by(|a, b| a.id.cmp(&b.id));

    let mut transliteration: Vec<TranslitProfile> =
        translit_with_names.into_iter().map(|(_, t)| t).collect();
    transliteration.sort_by(|a, b| a.id.cmp(&b.id));

    let mut sources = sources_file.source;
    sources.sort_by(|a, b| a.id.cmp(&b.id));

    let mut bases = basis_file.basis;
    bases.sort_by(|a, b| a.id.cmp(&b.id));

    let mut sounds = sounds_file.sound;
    sounds.sort_by(|a, b| a.id.cmp(&b.id));

    let pairings = pairings_file.pairing;

    let payload = RulePackPayload {
        sounds,
        sources,
        bases,
        scripts,
        phonology,
        orthography,
        transliteration,
        pairings,
        rune_links: rune_links_list,
    };

    encode_rule_pack(content_version, &payload).map_err(|err| {
        AuthoringError::new(
            AuthoringErrorKind::RulePack,
            "rule_pack",
            "pack",
            err.to_string(),
        )
    })
}

/// Reads a `data/` directory from disk, validates all files, and compiles a rule pack.
pub fn compile_rule_pack_from_dir(
    data_dir: &Path,
    content_version: &str,
) -> Result<Vec<u8>, AuthoringError> {
    let sources_src = read_file_string(&data_dir.join("sources.toml"))?;
    let basis_src = read_file_string(&data_dir.join("basis.toml"))?;
    let sounds_src = read_file_string(&data_dir.join("sounds.toml"))?;
    let pairings_src = read_file_string(&data_dir.join("pairings.toml"))?;

    let scripts_vec = read_toml_dir(&data_dir.join("scripts"), "scripts")?;
    let phonology_vec = read_toml_dir(&data_dir.join("phonology"), "phonology")?;
    let orthography_vec = read_toml_dir(&data_dir.join("orthography"), "orthography")?;
    let translit_vec = read_toml_dir(&data_dir.join("translit"), "translit")?;

    let script_refs: Vec<(&str, &str)> = scripts_vec
        .iter()
        .map(|(n, s)| (n.as_str(), s.as_str()))
        .collect();
    let phon_refs: Vec<(&str, &str)> = phonology_vec
        .iter()
        .map(|(n, s)| (n.as_str(), s.as_str()))
        .collect();
    let ortho_refs: Vec<(&str, &str)> = orthography_vec
        .iter()
        .map(|(n, s)| (n.as_str(), s.as_str()))
        .collect();
    let translit_refs: Vec<(&str, &str)> = translit_vec
        .iter()
        .map(|(n, s)| (n.as_str(), s.as_str()))
        .collect();

    let inputs = AuthoringInputs {
        sources: ("sources.toml", &sources_src),
        basis: ("basis.toml", &basis_src),
        sounds: ("sounds.toml", &sounds_src),
        pairings: ("pairings.toml", &pairings_src),
        scripts: &script_refs,
        phonology: &phon_refs,
        orthography: &ortho_refs,
        transliteration: &translit_refs,
    };

    let rune_links_path = data_dir.join("rune-links.toml");
    let rune_links_src = if rune_links_path.exists() {
        Some(read_file_string(&rune_links_path)?)
    } else {
        None
    };

    compile_rule_pack_from_inputs_with_links(
        content_version,
        &inputs,
        rune_links_src.as_deref().map(|s| ("rune-links.toml", s)),
    )
}

fn read_file_string(path: &Path) -> Result<String, AuthoringError> {
    std::fs::read_to_string(path).map_err(|err| {
        AuthoringError::new(
            AuthoringErrorKind::Io,
            path.display().to_string(),
            "file",
            err.to_string(),
        )
    })
}

fn read_toml_dir(dir: &Path, label: &str) -> Result<Vec<(String, String)>, AuthoringError> {
    let entries = std::fs::read_dir(dir).map_err(|err| {
        AuthoringError::new(
            AuthoringErrorKind::Io,
            dir.display().to_string(),
            "directory",
            err.to_string(),
        )
    })?;
    let mut paths = Vec::new();
    for entry_res in entries {
        let entry = entry_res.map_err(|err| {
            AuthoringError::new(
                AuthoringErrorKind::Io,
                dir.display().to_string(),
                "directory",
                err.to_string(),
            )
        })?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("toml") {
            paths.push(path);
        }
    }
    paths.sort();
    let mut files = Vec::with_capacity(paths.len());
    for path in paths {
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .map_or_else(|| path.display().to_string(), |n| format!("{label}/{n}"));
        let content = read_file_string(&path)?;
        files.push((file_name, content));
    }
    Ok(files)
}

// Authoring-only TOML DTOs supporting single-or-array pattern syntax.

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum OneOrMany<T> {
    One(T),
    Many(Vec<T>),
}

impl<T> OneOrMany<T> {
    fn into_vec(opt: Option<Self>) -> Vec<T> {
        match opt {
            None => Vec::new(),
            Some(Self::One(item)) => vec![item],
            Some(Self::Many(items)) => items,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum TomlFlatSegmentPattern {
    Boundary(Boundary),
    Spec(Box<TomlFlatSegmentPatternSpec>),
}

#[derive(Debug, Deserialize)]
struct TomlFlatSegmentPatternSpec {
    sound: Option<OneOrMany<String>>,
    letter: Option<OneOrMany<String>>,
    boundary: Option<OneOrMany<Boundary>>,
    class: Option<OneOrMany<SoundClass>>,
    height: Option<OneOrMany<VowelHeight>>,
    backness: Option<OneOrMany<VowelBackness>>,
    round: Option<OneOrMany<YesNo>>,
    length: Option<OneOrMany<SegmentLength>>,
    nasal: Option<OneOrMany<YesNo>>,
    place: Option<OneOrMany<Place>>,
    manner: Option<OneOrMany<Manner>>,
    voice: Option<OneOrMany<YesNo>>,
    same_as: Option<u8>,
}

impl TomlFlatSegmentPattern {
    fn into_canonical(self) -> FlatSegmentPattern {
        match self {
            Self::Boundary(b) => FlatSegmentPattern::Boundary(b),
            Self::Spec(s) => FlatSegmentPattern::Spec(Box::new(FlatSegmentPatternSpec {
                sound: OneOrMany::into_vec(s.sound),
                letter: OneOrMany::into_vec(s.letter),
                boundary: OneOrMany::into_vec(s.boundary),
                class: OneOrMany::into_vec(s.class),
                height: OneOrMany::into_vec(s.height),
                backness: OneOrMany::into_vec(s.backness),
                round: OneOrMany::into_vec(s.round),
                length: OneOrMany::into_vec(s.length),
                nasal: OneOrMany::into_vec(s.nasal),
                place: OneOrMany::into_vec(s.place),
                manner: OneOrMany::into_vec(s.manner),
                voice: OneOrMany::into_vec(s.voice),
                same_as: s.same_as,
            })),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum TomlSegmentPattern {
    Boundary(Boundary),
    Spec(Box<TomlSegmentPatternSpec>),
}

#[derive(Debug, Deserialize)]
struct TomlSegmentPatternSpec {
    sound: Option<OneOrMany<String>>,
    letter: Option<OneOrMany<String>>,
    boundary: Option<OneOrMany<Boundary>>,
    class: Option<OneOrMany<SoundClass>>,
    height: Option<OneOrMany<VowelHeight>>,
    backness: Option<OneOrMany<VowelBackness>>,
    round: Option<OneOrMany<YesNo>>,
    length: Option<OneOrMany<SegmentLength>>,
    nasal: Option<OneOrMany<YesNo>>,
    place: Option<OneOrMany<Place>>,
    manner: Option<OneOrMany<Manner>>,
    voice: Option<OneOrMany<YesNo>>,
    same_as: Option<u8>,
    #[serde(default)]
    any_of: Vec<TomlFlatSegmentPattern>,
}

impl TomlSegmentPattern {
    fn into_canonical(self) -> SegmentPattern {
        match self {
            Self::Boundary(b) => SegmentPattern::Boundary(b),
            Self::Spec(s) => SegmentPattern::Spec(Box::new(SegmentPatternSpec {
                sound: OneOrMany::into_vec(s.sound),
                letter: OneOrMany::into_vec(s.letter),
                boundary: OneOrMany::into_vec(s.boundary),
                class: OneOrMany::into_vec(s.class),
                height: OneOrMany::into_vec(s.height),
                backness: OneOrMany::into_vec(s.backness),
                round: OneOrMany::into_vec(s.round),
                length: OneOrMany::into_vec(s.length),
                nasal: OneOrMany::into_vec(s.nasal),
                place: OneOrMany::into_vec(s.place),
                manner: OneOrMany::into_vec(s.manner),
                voice: OneOrMany::into_vec(s.voice),
                same_as: s.same_as,
                any_of: s
                    .any_of
                    .into_iter()
                    .map(TomlFlatSegmentPattern::into_canonical)
                    .collect(),
            })),
        }
    }
}

#[derive(Debug, Deserialize)]
struct TomlRuleDef {
    id: String,
    stage: RuleStage,
    note: String,
    #[serde(default)]
    warning: Option<String>,
    r#match: Vec<TomlSegmentPattern>,
    #[serde(default)]
    left: Vec<TomlSegmentPattern>,
    #[serde(default)]
    right: Vec<TomlSegmentPattern>,
    action: RuleAction,
    mode: RuleMode,
    #[serde(default)]
    replaces: Option<String>,
    #[serde(default)]
    skip_if_word_has: Vec<String>,
    status: RuleStatus,
    status_note: Option<String>,
    check: RuleCheck,
    sources: Vec<String>,
    #[serde(default)]
    examples: Vec<String>,
    since: Option<String>,
    #[serde(default)]
    read: Vec<ReadExpansion>,
}

impl TomlRuleDef {
    fn into_canonical(self) -> RuleDef {
        RuleDef {
            id: self.id,
            stage: self.stage,
            note: self.note,
            warning: self.warning,
            r#match: self
                .r#match
                .into_iter()
                .map(TomlSegmentPattern::into_canonical)
                .collect(),
            left: self
                .left
                .into_iter()
                .map(TomlSegmentPattern::into_canonical)
                .collect(),
            right: self
                .right
                .into_iter()
                .map(TomlSegmentPattern::into_canonical)
                .collect(),
            action: self.action,
            mode: self.mode,
            replaces: self.replaces,
            skip_if_word_has: self.skip_if_word_has,
            status: self.status,
            status_note: self.status_note,
            check: self.check,
            sources: self.sources,
            examples: self.examples,
            since: self.since,
            read: self.read,
        }
    }
}

#[derive(Debug, Deserialize)]
struct TomlPhonologyFile {
    format_version: u32,
    id: String,
    version: String,
    language: String,
    notation: String,
    #[serde(default)]
    sources: Vec<String>,
    normalise: NormaliseConfig,
    segment: Vec<SegmentMapping>,
    #[serde(default)]
    rule: Vec<TomlRuleDef>,
}

#[derive(Debug, Deserialize)]
struct TomlOrthographyFile {
    format_version: u32,
    id: String,
    #[serde(default)]
    key_family: Option<String>,
    version: String,
    script: String,
    period: PeriodRange,
    #[serde(default)]
    sources: Vec<String>,
    #[serde(default)]
    direction: Option<OrthographyDirection>,
    rule: Vec<TomlRuleDef>,
}
