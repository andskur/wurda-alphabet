# wurda-alphabet

Pure-Rust engine for writing, transliterating, and reading historical scripts from data-driven rule packs, part of the [Wurda](https://github.com/andskur/wurda) project. It converts normalised language input into IPA sound features, applies ordered phonological and orthography rules with full step traces, and reads runes back into ranked candidate spellings without runtime I/O, network access, clocks, randomness, or `unsafe` code.

## Example

```rust
use wurda_alphabet::{Alphabet, AlphabetError, WriteRequest};

fn main() -> Result<(), AlphabetError> {
    let alpha = Alphabet::builtin();
    let rendered = alpha.write(&WriteRequest::new("*hundaz", "gem-pro.elder-futhark"))?;
    println!("{} ({}) -> alt {}", rendered.text, rendered.transliteration, rendered.alternatives[0].text);
    // Output: ᚺᚢᛞᚨᛉ (hudaz) -> alt ᚺᚢᚾᛞᚨᛉ
    Ok(())
}
```

## Status and Licence

Status: `0.5.0`, not released yet; `0.4.0` with Old English is published on crates.io and GitHub Releases (supports Elder Futhark, Younger Futhark in long-branch, short-twig, and staveless variants, medieval runes, the Gothic alphabet, and the Anglo-Saxon futhorc for Old English and Old Frisian; rule pack version `2026.12.12`). Elder Futhark spelling rules remain marked `check = "pending"` ahead of expert runological review.

Licensed under the Mozilla Public License, version 2.0 (see [LICENSE](LICENSE)).

## Capabilities and Shipped Data

- **Normalisation and phonology** ([data/phonology/gem-pro.wiktionary.toml](data/phonology/gem-pro.wiktionary.toml)): Normalises NFC/NFD input, letter case, leading `*`, and sourced typing variants while tracking caller byte spans, then segments onto the shared IPA sound inventory ([data/sounds.toml](data/sounds.toml)) and applies phonology rules.
- **Orthography writer** ([data/orthography/elder-futhark.early.toml](data/orthography/elder-futhark.early.toml)): Runs ordered `feature`, `cluster`, `letter`, and `separator` rules, returning Unicode runes, glyph spans, rule traces, selectable alternatives, warnings, writing direction, and profile basis metadata.
- **Transliteration** ([data/translit/elder-futhark.standard.toml](data/translit/elder-futhark.standard.toml)): Provides lossless 1-to-1 rune/divider transliteration plus lenient decoding for accepted aliases (`ng`, `R`).
- **Reader and lexicon ranking**: Computes canonical rune keys and inverts phonology/orthography rules under bounded search caps to rank candidate spellings against an optional `Lexicon` implementation.
- **Old English in the Anglo-Saxon futhorc** (`ang.futhorc`): 31 signs in [data/scripts/anglo-frisian-futhorc.toml](data/scripts/anglo-frisian-futhorc.toml), shared with later languages written in the futhorc, and Old English spelling in [data/orthography/futhorc.old-english.toml](data/orthography/futhorc.old-english.toml).
- **Old Frisian in the same runes** (`ofs.anglo-frisian-futhorc`): a convention, because the Frisian finds are several centuries older than the Old Frisian manuscripts. The rules follow the finds where they can ([data/orthography/futhorc.old-frisian.toml](data/orthography/futhorc.old-frisian.toml)).
- **Binary rule packs** (`WURDARP\0`): Compile-time `build.rs` validates every data file against the JSON Schemas in [schemas/](schemas/) and embeds the built-in pack (content version `2026.12.12`, covering Proto-Germanic Elder Futhark and Old Norse Younger Futhark long-branch, short-twig, staveless, and medieval runes, and Gothic in the Gothic alphabet and, as a convention, in Elder Futhark, and Old English and, as a convention, Old Frisian in the Anglo-Saxon futhorc); callers can also load packs from bytes via `Alphabet::from_rule_pack`.

## Crate Features

- Default (`[]`): Core runtime engine (`postcard`, `serde`, `sha2`, `unicode-normalization`), `wasm32-unknown-unknown` ready.
- `authoring` (`toml`, `serde_json`, `jsonschema`): Exposes `wurda_alphabet::authoring` for TOML parsing, Draft 2020-12 schema validation, and rule pack compilation.

## Building and Testing

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo check --target wasm32-unknown-unknown
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --all-features
```

See [docs/spec.md](docs/spec.md) for the engine specification, [docs/decisions.md](docs/decisions.md) for recorded choices, and [tests/vectors/golden_inscriptions.toml](tests/vectors/golden_inscriptions.toml) for inscription golden tests.
