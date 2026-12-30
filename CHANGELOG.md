# Changelog

All notable changes to `wurda-alphabet` are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.7.0] - 2026-12-30

### Added

- Public phonology segmentation API on `Alphabet::segment` returning `SegmentedPhonology` with `PhonologyUnit` and `PhonologyUnitKind` (sound IDs, classes, features, and input byte spans), plus `AlphabetError::UnknownPhonology`.

### Changed

- Existing rune writing, transliteration, and reading behavior is unchanged.

## [0.6.0] - 2026-12-27

### Added

- `LetterNameDef.description` (`bool`, default `false`) to mark modern labels or descriptions separately from historical rune names. Marked on `med.ae`, `med.oe`, `med.s-long`, `med.n-long`, `med.eng`, and `fu.cealc`.
- Cross-alphabet rune links in `data/rune-links.toml` validated against `schemas/rune-links.schema.json`, covering 121 sourced historical correspondences (`same`, `name`, `sign`, `derived`) across Elder Futhark, Younger Futhark (long-branch, short-twig, staveless), medieval runes, and Anglo-Saxon futhorc.
- Public types and API: `RuneLinkKind`, `RuneLinkDirection`, `RuneLinkDef`, `RuneLinksFile`, `ResolvedRuneLink`, `Alphabet::all_rune_links`, `Alphabet::rune_links`, and `authoring::compile_rule_pack_from_inputs_with_links`.

### Changed

- Bumped binary rule pack format to `2.0` because `LetterNameDef.description` and `RulePackPayload.rune_links` change the `postcard` layout. Format `1.x` packs are rejected with an `unsupported version` error; rebuild custom packs from source.
- Rejects `format_minor` values greater than `RULE_PACK_FORMAT_MINOR` with an `unsupported version` error.
- Bumped content rule pack version to `2026.12.13`.

## [0.5.0] - 2026-12-27

### Added

- Old Frisian spelling in the Anglo-Saxon futhorc (`ofs.anglo-frisian-futhorc`), marked as a convention.

### Fixed

- Tightened the Proto-Germanic property test for `ᛜᚷ` to allow it only at `nggw` positions.

## [0.4.0] - 2026-12-27

### Added

- Anglo-Saxon futhorc (`anglo-frisian-futhorc`, 31 runes) and Old English spelling (`ang.futhorc`), checked against 20 finds.

### Changed

- Scripts and pairings keep the order of `data/pairings.toml` instead of being sorted by id. The order of the older entries stays the same, and Old English comes last, so default scripts and the reading of bare runes do not change for the other languages.

## [0.3.0] - 2026-12-26

### Added

- The Gothic alphabet: script, letter-for-letter transliteration, and Gothic sounds in the usual Latin spelling (`got.gothic`).
- Gothic in the Elder Futhark (`got.elder-futhark`), marked as a convention of Wurda.
- `LetterDef.number`, the numeric value of a letter, and the shared sound `kʰ` for the Gothic letter `x`.
- `read` without a pairing recognises the Gothic alphabet, although the script has a `font_note`.

### Changed

- Rule packs built for `0.2.0` do not load, because `LetterDef` has a new field. Rebuild custom packs from their source files.
- `pairings()` and `scripts()` stay sorted by id, so the Gothic entries stand before the Old Norse and Younger Futhark ones and move their positions.
- Smaller wasm footprint in the lookup tables.

## [0.2.0] - 2026-12-25

### Added

- Younger Futhark rune variants (`long-branch`, `short-twig`, and `staveless`) and Old Norse spelling rules, including `o`-ogonek, word-final `R`, explicit `R` guard, and whole-word `ok` handling.
- Medieval dotted runes script, transliteration, and conversion rules.
- Shared `key_family` support across script variants for shared rune keys.
- `font_note` metadata on script profiles and rule warning metadata (`WarningKind::FontRequired`, `WarningKind::RuleNote`).
- 16 Younger Futhark golden inscription tests and reader inversion fixes.

### Changed

- Reduced Younger Futhark wasm footprint in reader and variant tables.

## [0.1.0] - 2026-12-19

### Added

- Pure-Rust engine for writing, transliterating, and reading historical scripts from data-driven rule packs without runtime I/O, network access, clocks, randomness, or `unsafe` code.
- Proto-Germanic (`gem-pro`) and Elder Futhark rule data compiled into an embedded rule pack with ordered phonological and orthography rules and full step traces.
- Reverse reading from runes into ranked candidate spellings.
- `crates.io` package metadata and packaging exclusion rules for release.
