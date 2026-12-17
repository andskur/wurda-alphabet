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

## 2026-12-17: Proto-Germanic Wiktionary normalisation substitutions, segment extensions, limits, and rule deferral

- **Question:** Which notation variants belong in `gem-pro.wiktionary.toml` (vs a separate Ringe profile), how are affix edge hyphens, repeated hyphens, limits, and source attribution handled, and how are `gem.gemination` and `gem.velar-nasal` verified?
- **Options:** Mix Ringe's `ǣ` / `ē` or Gothic `q` or unsourced tilde vowels into `gem-pro.wiktionary.toml` vs restrict it strictly to Wiktionary notation plus sourced typing/fricative variants; fail on the 187 affix edge-hyphen lemmas in the pinned Kaikki extract vs strip word-edge hyphens with trace; enforce limits in raw scalars vs NFC scalars with a raw-byte DoS cap; execute `gem.gemination` here vs defer rule execution to `SF-365`.
- **Choice:**
  1. Scope `gem-pro.wiktionary.toml` strictly to Wiktionary `gem-pro` notation plus sourced typing substitutes (`th` -> `þ`, `ē2` -> `ē₂`, `ē1`/`ē₁` -> `ē`, `ō̂`/`ô̄` -> `ô`, `ē̂`/`ê̄` -> `ê`, `ǭ̂` -> `ǫ̂`) and sourced voiced-fricative symbols (`ƀ`/`đ`/`ǥ` from `kroonen-2013`, `ð` from `ringe-2017` and `ipa-handbook-1999`, `β`/`ɣ` from `ipa-handbook-1999`), all marked `proposed = true` when outside the base `docs/spec.md` table. Exclude `ǣ` (Ringe uses `ē` for `ē₂`, colliding with Wiktionary `ē = ē₁`; track a dedicated `gem-pro.ringe` profile in `SF-349` / `SF-426`), `q` (Gothic transliteration, unsourced for PGmc), tilde-nasal vowels (unsourced), and bare `ǫ` (absent from `docs/spec.md` and zero occurrences in the 5,764-record `gem-pro-2026-10-01.jsonl` extract).
  2. Add optional `sources` on `SubstitutionRule` and `proposed` + `sources` on `SegmentMapping` in `schemas/phonology.schema.json`, `src/model.rs`, and `src/rulepack.rs`, requiring every `proposed` entry to cite at least one valid source key in `data/sources.toml`. Mark `ê` (attested in 7 Wiktionary extract lemmas such as `hidrê` and `hwandê`), `ē̂`/`ê̄` (which depend on `ê`), and direct `ŋ` as `proposed = true` with citations for `SF-349` / `SF-426`.
  3. Add `wiktionary-gem-pro` (with Wiktionary URL and `2026-10-01` access date), `ringe-2017`, and `kroonen-2013` to `data/sources.toml` (for `SF-426` `Sources` alignment).
  4. Strip one leading reconstruction asterisk per word and after compound element boundaries (`hlewa-*gastiz`), strip at most one leading and one trailing affix edge hyphen per word with a `proposed = true` `NormaliseStep` trace (`-ai`, `*ga-`, `*-ud-`), and leave repeated hyphens (`a--b`, `--iz`, `ga--`, `--`) to fail with `unmapped_input`. The two optional-infix headwords in the pinned extract (`ginn(ij)az`, `tat(t)uraz`) fail with `unmapped_input` on `(` unless a caller selects one spelling. Park affix edge-hyphen stripping on `SF-426`.
  5. Enforce `MAX_WRITE_CHARS = 256` on NFC characters (guarded by `MAX_WRITE_RAW_BYTES = 1024` before NFC) and `MAX_WRITE_WORDS = 32` on ASCII-space-separated words, returning `EmptyInput` when nothing remains after space collapsing, asterisk stripping, and edge-hyphen stripping.
  6. Keep `src/phonology.rs` `pub(crate)` until `Alphabet::write` (`SF-366`), include `gem.velar-nasal` (`status = "to_confirm"`, `check = "pending"`, noting its examples remain unverified by runtime rule execution until `SF-365`), and defer `gem.gemination` execution and segment-merge support to `SF-365` (tracked on `SF-426`).
- **Reason:** Prevents silent vowel collisions (`ǣ`/`ē`) and unsourced mappings, guarantees every proposed rule, substitution, and segment cites a source, validates 5,762/5,764 pinned Kaikki extract lemmas cleanly while explicitly bounding the 2 parenthesized optional-infix lemmas, and keeps limits NFC-fair and DoS-bounded.
- **Spec section:** Sound inventory, Phonology profiles (Normalise, Segment, Phonology rules), Limits, Errors, Testing and acceptance, Sources, SF-349, SF-364, SF-365, SF-426
- **PR:** https://github.com/andskur/wurda-alphabet/pull/8

## 2026-12-17: Declarative Merge action, span/feature propagation, and TraceStep semantics in the rule engine

- **Question:** How should multi-segment merging rules such as `gem.gemination` be represented, how do replacement/inserted segments inherit spans and features, how is `gem-pro.wiktionary` versioned pre-release, and what granularity does `TraceStep` use?
- **Options:** Split `gem.gemination` into two separate rules (`set` + `delete`) vs add `RuleAction::Merge(FeatureSet)` (TOML `merge = { ... }`); reset all features on single-sound `replace` vs carry compatible length/nasality; bump profile version pre-v0.1 vs keep `1.0.0` until v0.1 ships; emit one `TraceStep` per rule pass vs one `TraceStep` per non-overlapping match.
- **Choice:**
  1. Add `RuleAction::Merge(FeatureSet)` across `src/model.rs`, `schemas/phonology.schema.json`, and `schemas/orthography.schema.json`, requiring `match.len() >= 2` and sound-only match patterns (`set` and `merge` rules whose match patterns can match a boundary, letter, or separator are rejected at load time in `src/rulepack.rs`). `Merge` keeps `match[0]`'s sound identity, discards the other matched segments' features, applies the `FeatureSet` overrides, and takes the union `Span` across all matched segments. Track `merge` action documentation in [SF-426](https://linear.app/felag/issue/SF-426).
  2. In single-segment-to-single-sound `replace = { sounds = [...] }`, carry `length` (and `nasal` for vowels) only when the matched and replacement sound classes agree and the feature differs from the matched sound's inventory default, preserving gemination length on `*brannkaz` (`n:long` -> `ŋ:long`) while avoiding cross-class leakage or overwriting replacement defaults. Multi-sound and multi-segment replaces reset to inventory defaults. Track `replace` feature carry-over and multi-segment union spans in [SF-426](https://linear.app/felag/issue/SF-426).
  3. On multi-segment matches, `replace`, `insert_before`, and `insert_after` assign the union `Span` of all matched segments to each inserted or replaced segment (while `from_letter_table` preserves each matched segment's own `Span`).
  4. Emit one `TraceStep` per non-overlapping match in left-to-right rule order, formatting every segment feature that differs from the sound's inventory default in `before` and `after`. Keep `src/rules.rs` `pub(crate)` until `Alphabet::write` (`SF-366`) wires alternatives (`RuleToggle` with `max_alternatives`) and `TraceStep` into the public API.
  5. Keep `gem-pro.wiktionary` at `version = "1.0.0"` pre-release as rules become active during MS1; once v0.1 ships, rule changes bump profile versions per the Rule change flow.
- **Reason:** Expresses `gem.gemination` cleanly as one declarative rule, prevents runtime failures on invalid `set`/`merge` patterns by catching them at load time, preserves geminate length across `*brannkaz`, makes every trace entry self-contained, and keeps pre-v0.1 profile versioning consistent.
- **Spec section:** Rule engine, Phonology rules (`gem.gemination`, `gem.velar-nasal`), Interfaces (`TraceStep`), Rule change, SF-365, SF-426
- **PR:** https://github.com/andskur/wurda-alphabet/pull/9

## 2026-12-17: Elder Futhark orthography rule encoding, first-attestation warnings, and Writer API surface

- **Question:** How are `eld.labiovelar`, `eld.ng` / `eld.ng-split`, `eld.e1` / `eld.e2` / `eld.e2-eihwaz`, `eld.separator`, `eld.direction`, and period attestation warnings modeled in `data/orthography/elder-futhark.early.toml` and `src/writer.rs` while adhering strictly to the `docs/spec.md` spelling rule table?
- **Options:** Add new `RuleAction` / schema syntax for multi-sound branching (`eld.labiovelar`) vs split `eld.labiovelar` into `.kw`/`.gw`/`.hw` sound-expanding rules; put `default` rules ahead of `variant` overrides vs put each `variant` override ahead of its `default` rule; warn on `first_attested > period.to` vs `first_attested > period.from`; encode `eld.direction` as a dummy segment rule vs pairing/request renderer hint.
- **Choice:**
  1. Keep every rule's exact `mode`, `status`, `status_note`, and `check = "pending"` from `docs/spec.md`, including leaving nasals before stops omitted by default (`eld.nasal-stop` = `default`, `eld.nasal-stop-written` = `variant`).
  2. Encode `eld.labiovelar` as three `always` cluster rules (`eld.labiovelar.kw`, `eld.labiovelar.gw`, `eld.labiovelar.hw`) replacing `kʷ` -> `k w`, `gʷ` -> `g w`, `xʷ` -> `x w` so `eld.ng` (`[ŋ, g]` -> `elder.ingwaz`) handles `*ingwaz` (`ᛁᛜᚹᚨᛉ`) cleanly while remaining `ŋ` (such as `*bankiz`) maps through `eld.letters` (`ᛒᚨᛜᚲᛁᛉ`). Note that toggling `eld.ng` off without `eld.ng-split` yields `ᛁᛜᚷᚹᚨᛉ` via `eld.letters` fallback.
  3. Restrict `eld.length` to `[a, ɛ, i, o, u]` so `e:long` (`ē₂`) stays distinct from short `e` (`*swerdą`) when `eld.e2` / `eld.e2-eihwaz` run in the letter stage. Place each `variant` rule (`eld.ng-split`, `eld.nasal-stop-written`, `eld.e2-eihwaz`) ahead of its `default` counterpart so 1-rule variant toggles take effect without needing to pair-toggle the `default` off.
  4. Handle `eld.direction` via `PairingDefaults.direction` / `WriteRequest.direction` -> `Rendering.direction` (text always in logical order) rather than a dummy `[[rule]]` (since `[[rule]]` requires non-empty segment `match`).
  5. Emit `WarningKind::UnattestedInPeriod` whenever `first_attested > ortho.period.from` (so `elder.ingwaz`, `elder.pertho`, and `elder.eihwaz`, attested from ~400, warn inside the `150..=500` early period as stated in `docs/spec.md`). Export `WriteRequest`, `Rendering`, `Glyph`, `Alternative`, `RuleToggle`, `PairingRef`, `Stage`, `TraceStep`, `Warning`, and `WarningKind` in the public API (`RuleToggle { rule, active }`, `PairingRef` carrying pairing ID plus all three `ProfileRef`s).
- **Reason:** Preserves strict alignment with the draft table pending `SF-349` expert sign-off, requires zero unspec'd `RuleAction` changes, avoids false `ᛇ` variants on short `e`, ensures single-rule variant toggles work cleanly, and exposes the complete `Rust API` writer surface from `docs/spec.md`. Flagged `eld.labiovelar` decomposition, `variant`-before-`default` ordering, and `RuleToggle` / `PairingRef` / `Warning` structs for [SF-426](https://linear.app/felag/issue/SF-426) / `SF-349`.
- **Spec section:** Scripts (`First attestation`), Orthography profiles, Spelling rules, Writer, Interfaces (`Rust API`), SF-349, SF-366, SF-426
- **PR:** https://github.com/andskur/wurda-alphabet/pull/10

