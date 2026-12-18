# wurda-alphabet

Pure Rust engine for writing, transliterating, and reading historical scripts from data-driven rule packs. Built with `#![forbid(unsafe_code)]`, zero runtime I/O, network, clock, or randomness, integer-only ranking scores, deterministic ordering, and `wasm32-unknown-unknown` support.

Part of the [Wurda](https://github.com/andskur/wurda) project. See [docs/spec.md](docs/spec.md) for the full engine specification and [docs/decisions.md](docs/decisions.md) for logged implementation choices.

## Capabilities

- **Normalisation and phonology (`PhonologyProfile`)**: Normalises NFC/NFD Unicode, letter case, optional leading `*`, and sourced typing/fricative variants with exact caller byte `Span` tracking, then segments text onto the shared IPA sound inventory (`data/sounds.toml`) and runs phonology rules (for example `gem.gemination` and `gem.velar-nasal`).
- **Orthography writer (`Alphabet::write`)**: Applies ordered orthography rules across `feature`, `cluster`, `letter`, and `separator` stages, returning Unicode runes, `Glyph` entries with input spans, `TraceStep` provenance, distinct `Alternative` spellings (`eld.ng-split`, `eld.nasal-stop-written`, `eld.e2-eihwaz`), `Warning` diagnostics (`UnattestedInPeriod`, `DisputedSoundValue`, `InputSubstitution`), writing direction hints (`ltr`, `rtl`, `boustrophedon`), `Basis` text, and profile/rule-pack version metadata.
- **Lossless and lenient transliteration (`Alphabet::transliterate`, `Alphabet::from_transliteration`, `Alphabet::from_transliteration_lenient`)**: Strict 1-to-1 round-tripping between canonical runes/dividers and Latin transliteration, plus lenient decoding for accepted aliases (`ng`, `R`).
- **Reader and `Lexicon` ranking (`Alphabet::read`, `Alphabet::rune_keys`)**: Computes `<orthography>@<major>:<transliteration>` `RuneKey` values and inverts phonology/orthography rules under bounded per-word search caps to produce ranked `Candidate` spellings (supporting an in-memory `Lexicon` trait or lexicon-free expansion).
- **Binary rule packs (`WURDARP\0`)**: `build.rs` validates all data files against JSON Schemas (`schemas/`) and embeds the verified rule pack (`BUILTIN_RULE_PACK`) via `include_bytes!`; callers can also load packs from `&[u8]` at runtime via `Alphabet::from_rule_pack`. New scripts, notations, or periods can be added via rule packs without changing engine code.

## Shipped Data and Profiles (v0.1)

Built-in rule pack content version `2026.12.6` ships Proto-Germanic in Elder Futhark (`gem-pro.elder-futhark`):

- **Script**: `elder-futhark` (`data/scripts/elder-futhark.toml`), containing all 24 runes across three aettir, `standard` and `kylver` row orders, variant forms, and dividers (`single-dot` `᛫`, `double-dot` `᛬`, `cross` `᛭`).
- **Phonology profile**: `gem-pro.wiktionary` (`data/phonology/gem-pro.wiktionary.toml`), covering Proto-Germanic in Wiktionary notation plus sourced typing and fricative substitutes.
- **Orthography profile**: `elder-futhark.early` (`data/orthography/elder-futhark.early.toml`), implementing the draft spelling rules from `docs/spec.md` (`150-500` proposed period; rule `check` markers remain `pending` ahead of expert review).
- **Transliteration profile**: `elder-futhark.standard` (`data/translit/elder-futhark.standard.toml`).
- **Pairing**: `gem-pro.elder-futhark` (`data/pairings.toml`) with basis `basis.gem-pro.elder-futhark` (`data/basis.toml`) and cited bibliography (`data/sources.toml`).

## Crate Features

- `default` (`[]`): Core runtime engine (`postcard`, `serde`, `sha2`, `unicode-normalization`), `wasm32-unknown-unknown` ready with zero disk I/O.
- `authoring` (`toml`, `serde_json`, `jsonschema`): Exposes `wurda_alphabet::authoring` for parsing TOML rule files, validating against the Draft 2020-12 JSON Schemas in [schemas/](schemas/), and compiling `WURDARP\0` rule packs.

## Usage

```rust
use wurda_alphabet::{Alphabet, AlphabetError, ReadRequest, WriteRequest};

fn main() -> Result<(), AlphabetError> {
    let alpha = Alphabet::builtin();

    // Write Proto-Germanic into Elder Futhark with main + alternative renderings.
    let rendered = alpha.write(&WriteRequest::new("*hundaz", "gem-pro.elder-futhark"))?;
    assert_eq!(rendered.text, "ᚺᚢᛞᚨᛉ");
    assert_eq!(rendered.transliteration, "hudaz");
    assert_eq!(rendered.alternatives[0].text, "ᚺᚢᚾᛞᚨᛉ");

    // Lossless transliteration round-trip.
    let latin = alpha.transliterate("elder-futhark", "ᚺᚨᚱᛃᚨ")?;
    assert_eq!(latin, "harja");
    assert_eq!(alpha.from_transliteration("elder-futhark", &latin)?, "ᚺᚨᚱᛃᚨ");

    // Read runes back into candidate spellings and canonical rune keys.
    let reading = alpha.read(&ReadRequest::new("ᚺᛁᛚᛞᛁᛉ", Some("gem-pro.elder-futhark")), None)?;
    assert_eq!(reading.words[0].rune_key.as_str(), "elder-futhark.early@1:hildiz");
    assert!(reading.words[0].candidates.iter().any(|c| c.text == "hildiz"));

    let keys = alpha.rune_keys("gem-pro.elder-futhark", "*hundaz")?;
    assert_eq!(keys.len(), 2);
    Ok(())
}
```

## Building and Testing

```bash
# Build core library (no authoring dependencies)
cargo build

# Build including TOML / JSON Schema authoring module
cargo build --all-features

# Check WebAssembly target
cargo check --target wasm32-unknown-unknown

# Run formatting, lints, docs, and all tests (including golden inscription vectors)
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo test --test golden_inscriptions --all-features
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --all-features
```

Golden inscription and rule-table conformance vectors live in [tests/vectors/golden_inscriptions.toml](tests/vectors/golden_inscriptions.toml).

## Licence

Licensed under the Mozilla Public License, version 2.0 (see [LICENSE](LICENSE)).
