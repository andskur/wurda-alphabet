# Changelog

All notable changes to `wurda-alphabet` are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Anglo-Saxon futhorc (`anglo-frisian-futhorc`, 31 runes) and Old English spelling (`ang.futhorc`), checked against 20 finds.
- Old Frisian spelling in the same runes (`ofs.anglo-frisian-futhorc`), marked as a convention.

### Changed

- Scripts and pairings keep the order of `data/pairings.toml` instead of being sorted by id. The order of the existing ones is the same.

## [0.1.0] - 2026-12-19

### Added

- Pure-Rust engine for writing, transliterating, and reading historical scripts from data-driven rule packs without runtime I/O, network access, clocks, randomness, or `unsafe` code.
- Proto-Germanic (`gem-pro`) and Elder Futhark rule data compiled into an embedded rule pack with ordered phonological and orthography rules and full step traces.
- Reverse reading from runes into ranked candidate spellings.
- `crates.io` package metadata and packaging exclusion rules for release.
