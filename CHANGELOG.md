# Changelog

All notable changes to `wurda-alphabet` are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-19

### Added

- Pure-Rust engine for writing, transliterating, and reading historical scripts from data-driven rule packs without runtime I/O, network access, clocks, randomness, or `unsafe` code.
- Proto-Germanic (`gem-pro`) and Elder Futhark rule data compiled into an embedded rule pack with ordered phonological and orthography rules and full step traces.
- Reverse reading from runes into ranked candidate spellings.
- `crates.io` package metadata and packaging exclusion rules for release.
