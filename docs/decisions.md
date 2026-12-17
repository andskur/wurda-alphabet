# Wurda Alphabet engineering and linguistic decisions

This log records engineering and linguistic choices made while building `wurda-alphabet` where the specification is silent, open, or amended. Cross-crate decisions shared with `wurda-morphology` and `wurda-lexicon` live in `wurda/docs/decisions.md`.

## 2026-12-17: Citing ipa-handbook-1999 for phonological feature values

- **Question:** Which source backs the articulatory feature values (`height`, `backness`, `round`, `place`, `manner`, `voice`) in `data/sounds.toml`?
- **Options:** Leave `sounds.toml` features unsourced or invent an unattributed note vs cite the *Handbook of the International Phonetic Association* (Cambridge University Press, 1999) under source key `ipa-handbook-1999`.
- **Choice:** Add `ipa-handbook-1999` to `data/sources.toml` and cite it on every sound entry in `data/sounds.toml`. Request an addition to the Sources section of `docs/spec.md` (tracked in `SF-426`).
- **Reason:** `docs/spec.md` requires articulatory features on every sound in `sounds.toml` and lists IPA symbols, but its Sources section names no phonological handbook; citing the IPA Handbook grounds the feature matrix in an authoritative source without inventing linguistic facts.
- **Spec section:** Sound inventory, Sources, SF-362, SF-426
- **PR:** https://github.com/andskur/wurda-alphabet/pull/6

## 2026-12-17: Shared mid-front features for e and ɛ in the three-height vowel scale

- **Question:** How should `e` (`e`) and `ɛ` (`ɛ`) be represented in `data/sounds.toml` when the specification's `height` feature only permits `high`, `mid`, and `low`?
- **Options:** Expand `sounds.schema.json` with unspec'd `close-mid` and `open-mid` values vs keep both `e` and `ɛ` at `height = "mid"`, `backness = "front"`, `round = "no"`, `length = "short"` within the current schema and raise a spec open point.
- **Choice:** Keep both `e` and `ɛ` with `height = "mid"`, `backness = "front"`, `round = "no"`, `length = "short"`, `nasal = "no"` in `data/sounds.toml` for `SF-362`, and flag a spec open point in `SF-426` to either add `close-mid` and `open-mid` vowel heights or require rules distinguishing `e` (`ē₂`) and `ɛ` (`ē₁`) to match by sound ID.
- **Reason:** Preserves strict alignment with the specification's feature enum values while making the constraint explicit before orthography rules are written in `SF-366`.
- **Spec section:** Sound inventory, Spelling rules (`eld.e1`, `eld.e2`), SF-362, SF-426
- **PR:** https://github.com/andskur/wurda-alphabet/pull/6

## 2026-12-17: Required letter-level sources and deferred handbook fields in Elder Futhark

- **Question:** How are letter-level attributes (code point, transliteration, ætt, sounds, `first_attested`) sourced in `scripts/*.toml`, and how are tradition names and earliest attestation dates handled prior to the expert handbook check?
- **Options:** Leave letter-level values without a `sources` field or invent Old English / Old Norse rune names and attestation dates vs require a non-empty `sources` array on every `[[letter]]` and defer unverified tradition names and remaining `first_attested` dates to the handbook check.
- **Choice:** Require `sources` (`minItems: 1`) on every `[[letter]]` in `schemas/script.schema.json`, `LetterDef`, and `validate_indexed_payload`. Cite `["wikipedia-elder-futhark", "unicode-runic"]` on the 24 Elder Futhark letters (plus `"wikipedia-eihwaz"` on `elder.eihwaz`, with `first_attested = 400` on `elder.eihwaz`, `elder.pertho`, and `elder.ingwaz` backed by `docs/spec.md` / `wikipedia-elder-futhark`). Leave non-Proto-Germanic tradition names and the remaining 21 `first_attested` dates unset until the handbook check against `barnes-2012` and `antonsen-1975`.
- **Reason:** Ensures every name and value in the script file cites a valid source while strictly avoiding invented dates or forms.
- **Spec section:** Scripts, Sources, SF-362, SF-426
- **PR:** https://github.com/andskur/wurda-alphabet/pull/6

## 2026-12-17: Strict vs lenient transliteration, single profile per script, and whitespace policy

- **Question:** How should `from_transliteration` resolve the conflict between `accepted = ["ng"]` (colliding with `n` + `g` = `ᚾᚷ`) and 1-to-1 lossless round-tripping, and how should multiple transliteration profiles per script and whitespace be handled?
- **Options:** Apply `accepted` aliases (`ng`, `R`) inside default `from_transliteration` (breaking round-trip on `ᚾᚷ` / `eld.ng-split`) vs keep `from_transliteration` as the strict 1-to-1 inverse of `transliterate` and expose `from_transliteration_lenient` for `accepted` aliases; pick a profile per script by naming heuristic vs allow at most one transliteration profile per script until an explicit selector API exists.
- **Choice:**
  1. `from_transliteration` is the strict 1-to-1 inverse of `transliterate` using only canonical letter and separator outputs, so every sequence of Elder Futhark runes (including `ᚾᚷ` / `ᛁᚾᚷᚹᚨᛉ`) and separators round-trips without loss.
  2. `from_transliteration_lenient` applies profile `accepted` aliases (`ng` -> `ᛜ`, `R` -> `ᛉ`, and any separator `accepted` inputs) longest-match-first and case-sensitively. Flagged `SF-426` to decide whether lenient aliases ever become default and whether the Rust API specification adds `from_transliteration_lenient` (or an options flag).
  3. Both `from_transliteration` and `from_transliteration_lenient` normalize non-NFC input per combining cluster while falling back to raw caller characters on unmapped clusters, preserving exact caller byte spans and consistent `unknown_character` reporting across NFC and NFD inputs.
  4. `transliterate` accepts script separators (`᛫`, `᛬`, `᛭`), ASCII space `' '`, variant rune code points (`ᚻ` -> `h`), and typed separator aliases (`·`, `:`). Only ASCII space `' '` is accepted as whitespace across transliteration methods (tab, newline, NBSP return `unknown_character`), and `""` returns `Ok("")` (`EmptyInput` stays reserved for `write` and `read`).
  5. Rule pack validation rejects more than one transliteration profile per script, requires every coded letter in the script to be mapped with matching `translit` / `accepted_translit`, and enforces prefix-free strict outputs (across letters, separators, and `' '`).
- **Reason:** Eliminates the `ᚾᚷ` / `ng` contradiction without losing `ng` / `R` support, guarantees greedy longest-match strict decoding is uniquely decodable and lossless for every valid rule pack, prevents silent profile shadowing, and preserves exact caller spans and consistent error characters across NFC and NFD inputs.
- **Spec section:** Scripts (Separators), Transliteration profiles, Rust API, Errors, Testing and acceptance, SF-363, SF-426
- **PR:** https://github.com/andskur/wurda-alphabet/pull/7

## 2026-12-17: Proto-Germanic normalisation substitutions, vowel/ŋ mappings, limits, and rule deferral

- **Question:** How should `gem-pro.wiktionary.toml` cover Ringe/Kroonen handbook notations and `gem-pro` extract vowels (`ê`, `ǫ`, `ą̄`, `ų̄`, direct `ŋ`), how should whitespace and input limits behave during normalisation, and should `gem.gemination` wait for `SF-365`?
- **Options:** Expose speculative `pub` normalise/segment APIs not in `docs/spec.md` vs keep `src/phonology.rs` `pub(crate)`; invent a `RuleAction::Merge` wire variant before `SF-365` vs implement `gem.velar-nasal` now and defer `gem.gemination` to `SF-365`; include handbook substitutions (`ǣ`, `ē₁`, `ē1`, `đ`, `ð`, `ƀ`, `β`, `ǥ`, `ɣ`, `q`, tilde-nasals `ã`/`ĩ`/`õ`/`ũ`) as `proposed = true` substitutions vs leave Ringe/Kroonen inputs returning `unmapped_input`.
- **Choice:**
  1. Keep `src/phonology.rs` `pub(crate)` until `Alphabet::write` (`SF-366`) lands so the public Rust API stays aligned with `docs/spec.md`, and add unit plus property tests inside `src/phonology.rs` alongside schema/integrity tests in `tests/phonology.rs`.
  2. Add `wiktionary-gem-pro`, `ringe-2017`, and `kroonen-2013` to `data/sources.toml`. Encode Ringe/Kroonen/typing variants (`ǣ`/`ē₁`/`ē1` -> `ē`, `đ`/`ð` -> `d`, `ƀ`/`β` -> `b`, `ǥ`/`ɣ` -> `g`, `q` -> `kw`, tilde-nasals -> ogonek equivalents, reverse-ordered circumflex+macron forms) in `[[normalise.substitutions]]` marked `proposed = true` for expert confirmation in `SF-349` (and note on `SF-426` / `Sources`).
  3. Add segment mappings for `ê` (`ɛ`, `overlong`, matching real Wiktionary lemmas such as `hidrê` and `hwandê`), `ą̄`, `ǫ`, `ų̄`, and direct `ŋ` alongside all segments listed in `docs/spec.md`. Reject duplicate `segment.notation` entries and features on `#`/`+` boundary segments in `validate_indexed_payload`.
  4. Enforce the `Limits` (`256` characters before work starts, `32` ASCII-space-separated words) and return `EmptyInput` when nothing remains after trimming ASCII spaces and stripping word-leading `*`. Non-ASCII whitespace (`\t`, `\n`, NBSP) and stray hyphens outside element boundaries return `UnmappedInput` with exact caller byte spans.
  5. Include `gem.velar-nasal` (`status = "to_confirm"`, `check = "pending"`) in `gem-pro.wiktionary.toml` and defer `gem.gemination` (which merges two identical consonants into one long consonant covering both spans) to `SF-365` when segment merging in the rule engine is designed.
- **Reason:** Guarantees canonical equivalence across Wiktionary, Ringe, and Kroonen inputs with exact caller byte spans across NFC and NFD, respects `docs/spec.md`'s narrow public Rust API and binary stability until `SF-365`, and keeps unsourced or unreviewed handbook mappings explicitly flagged `proposed = true` for `SF-349`.
- **Spec section:** Sound inventory, Phonology profiles (Normalise, Segment, Phonology rules), Limits, Errors, Rust API, Sources, SF-349, SF-364, SF-365, SF-426
- **PR:** https://github.com/andskur/wurda-alphabet/pull/8

