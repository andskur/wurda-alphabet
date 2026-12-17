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

## 2026-12-17: Typed separator aliases, case-sensitive longest-match, and empty input in transliteration

- **Question:** How should `Alphabet::transliterate` and `Alphabet::from_transliteration` handle typed separator aliases (`:` and `·`), accepted multi-character/cased inputs (`ng`, `R`), and empty strings?
- **Options:** Reject `:` / `·` in `transliterate` vs preserve them as typed separator inputs per the Scripts section; fold case on Latin input vs match case-sensitively longest-match-first; return `EmptyInput` on `""` vs act as identity on `""`.
- **Choice:**
  1. `transliterate` accepts script separator characters (`᛫`, `᛬`, `᛭`), ASCII space `' '`, variant rune code points (such as `ᚻ` -> `h`), and typed separator aliases (`·`, `:`) when defined as separator outputs on the profile.
  2. `from_transliteration` normalizes non-NFC input to NFC, then scans longest-match-first and case-sensitively so `ng` maps to `ᛜ` (`elder.ingwaz`) rather than `ᚾᚷ`, and `R` maps to `ᛉ` (`elder.algiz`) while `r` maps to `ᚱ` (`elder.raido`). Because `ng` is accepted for `elder.ingwaz`, an adjacent `ᚾᚷ` rune pair (as in `eld.ng-split`) transliterates to `"ng"` and maps back to `ᛜ` rather than `ᚾᚷ`; every individual letter and separator, and every rune sequence without adjacent `ᚾᚷ`, round-trips identically (flagging `SF-426` if `ng` should instead be gated behind a lenient mode).
  3. Both `transliterate` and `from_transliteration` validate `script` first (returning `UnknownScript` if missing) and return `Ok("")` on `""` so string round-trip holds for all lengths; `EmptyInput` remains reserved for `write` and `read` per the Errors table.
- **Reason:** Keeps transliteration lossless and 1-to-1 for every letter and separator while supporting typed separator inputs and scholarly conventions (`ng`, `R`) directly from profile data.
- **Spec section:** Scripts (Separators), Transliteration profiles, Rust API, Errors, Testing and acceptance, SF-363, SF-426
- **PR:** https://github.com/andskur/wurda-alphabet/pull/7

