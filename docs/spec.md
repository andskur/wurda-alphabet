# Wurda: Alphabet engine specification

- Source: https://app.notion.com/p/439a0a73ae618165b836f77e4bb17aac
- Last edited in Notion: `2026-12-17T01:19:35.546Z`

---

Wurda Alphabet engine. Specification, draft, 17 December 2026. Epic [SF-357](https://linear.app/felag/issue/SF-357), spec task [SF-343](https://linear.app/felag/issue/SF-343), spelling rules task [SF-349](https://linear.app/felag/issue/SF-349). Parent: <mention url="https://app.notion.com/p/439a0a73ae618167bab3c21f86bd39cc">Wurda: high-level architecture, 17 December 2026</mention>.

# Summary

The Alphabet engine writes words in historical scripts, transliterates them and reads them back. Writing runs through a shared sound layer in two stages: a phonology profile turns a language's notation into a sequence of sounds, and an orthography profile turns those sounds into the letters of one script as it was used in one period. A pairing joins one of each, such as Proto-Germanic in Elder Futhark, and carries a basis that says what the rules rest on. Every rule that fires is logged with its input span, so each rune in a result traces back to the letters it came from and to the sources behind the rule. Where inscriptions vary, the writer returns alternatives next to the main rendering. Reading runs the stages backwards: runes become a transliteration, then candidate sound sequences, then candidate words in the language's notation, ranked through a `Lexicon` interface that the SDK fills from the dictionary. The engine has no I/O, depends on no other Wurda crate and gives the same output for the same input on every platform. v0.1 covers Elder Futhark and Proto-Germanic in Wiktionary's notation. Rules are written in TOML, checked against JSON Schemas and compiled into a binary rule pack inside the crate; a newer rule pack can be loaded at run time. Items marked *proposed* are not yet agreed. The spelling rule table is a draft from the sources named and needs an expert check before release.

# Requirements

## Functional

- Write a Proto-Germanic word, phrase or name, given in Wiktionary's notation, in Elder Futhark: Unicode runes, a glyph list with spans, the transliteration, the trace, warnings, the pairing and its basis.
- Return alternative renderings where inscriptions vary, for example a nasal written or left out before a stop, each with the rules that produced it.
- Accept typing substitutes and handbook variants as input (th for þ, ƕ for hw, ē2 for ē₂) and list every substitution in the trace.
- Transliterate runes to the standard Latin transliteration and back, without loss.
- Read runes into ranked candidate words, through the `Lexicon` interface when the caller provides one, and as unranked candidates when it does not.
- Compute a rune key for a word: the value the Lexicon builder stores in the pack, so reading a known word is one lookup.
- List scripts, letters, pairings and profiles with versions, names, sound values and sources.
- Warn when a rendering uses a letter the chosen period does not attest, or a letter whose sound value is disputed.
- Add a script, a language or a period with data files only, no engine change.

## Non-functional

- No I/O, network, clock or randomness in the engine; no unsafe code (*proposed*: `#![forbid(unsafe_code)]`); builds for `wasm32-unknown-unknown`.
- Deterministic: the same input and rule pack version give the same output and trace, byte for byte as JSON, on every platform. Integer scores only; no map iteration order in any output.
- Writing a word under 50 µs and reading an 8-rune word under 2 ms with a Lexicon, on a laptop (*proposed*), checked by benchmarks in CI.
- Engine plus built-in rule pack under 200 KB gzipped as wasm (*proposed*), inside the 500 KB budget for all engines.
- Hard caps on input length and on reading candidates, so no input can make the reader run away.

# Architecture

```mermaid
flowchart LR
  subgraph Write
    IN[Text in a notation] --> NO[Normalise]
    NO --> SG[Segment into sounds]
    SG --> PR[Phonology rules]
    PR --> OR[Orthography rules]
    OR --> LT[Letter IDs]
    LT --> OUT[Runes, glyphs, transliteration, trace]
  end
  subgraph Read
    RU[Runes] --> TB[Script table]
    TB --> TL[Transliteration]
    TB --> RK[Rune key lookup]
    TB --> IO[Inverted orthography]
    IO --> IP[Inverted phonology]
    IP --> CA[Candidate words]
    RK --> RA[Ranking]
    CA --> RA
  end
  LX[Lexicon interface, from the SDK] --> RK
  LX --> RA
```

- Data: the sound inventory, scripts, phonology profiles, orthography profiles, transliteration profiles and pairings, compiled into one rule pack.
- Code: the rule pack loader, one rule engine used by both stages, the writer, the transliterator, the reader and the rune key function.
- Authoring code (TOML parsing, schema checks, compiling the rule pack, the golden test runner) sits behind the `authoring` feature, so the TOML parser never reaches apps.

## Sound inventory

One shared file, `sounds.toml`, for every language and script. Each sound has an ID, an IPA symbol, a class and features. Long, overlong and nasal vowels are the same sound with features set, so a rule can match any long vowel once.

| Feature | Values | Applies to |
| --- | --- | --- |
| class | vowel, consonant | all sounds |
| height | high, mid, low | vowels |
| backness | front, central, back | vowels |
| round | yes, no | vowels |
| length | short, long, overlong | vowels; short or long for consonants (gemination) |
| nasal | yes, no | vowels |
| place | labial, dental, alveolar, palatal, velar, labiovelar | consonants |
| manner | stop, fricative, nasal, lateral, rhotic, approximant | consonants |
| voice | yes, no | consonants |

Sounds in v0.1, enough for Proto-Germanic. The inventory grows with each language.

| Sound ID | IPA | Notes |
| --- | --- | --- |
| a | a | ą is a with nasal set |
| e | e | ē₂ is e with length long |
| ɛ | ɛ | ē (ē₁) is ɛ with length long |
| i | i |  |
| o | o | long or overlong in Proto-Germanic: ō, ô, ǭ, ǫ̂ |
| u | u |  |
| p, t, k | p, t, k |  |
| b, d, g | b, d, g | fricative values β, ð, ɣ are not separate sounds, because no script in scope tells them apart |
| kʷ, gʷ | kʷ, gʷ | kw and gw in the notation |
| f | ɸ |  |
| θ | θ | þ in the notation |
| x | x | h in the notation |
| xʷ | xʷ | hw in the notation |
| s, z | s, z |  |
| m, n | m, n |  |
| ŋ | ŋ | n before a velar, made by a phonology rule |
| l, r | l, r |  |
| j, w | j, w |  |

Boundaries are segments too: `#` for a word boundary and `+` for an element boundary inside a compound (\*hlewa+gastiz). Orthography rules can see them; they never become letters.

## Scripts

One file per script, `scripts/elder-futhark.toml`. Each letter has a stable ID, a Unicode code point where one exists, the standard transliteration and accepted alternatives, its names (name, language, source, uncertain flag), the sounds it stands for, its group, its position in each known row order, the period it is first attested and its variant shapes (ID, description, code point where one exists, region or period, source).

Elder Futhark letters in v0.1. Names, values and uncertainty marks follow the current Elder Futhark overview on Wikipedia and are to be replaced by handbook references during the expert check.

| Letter ID | Rune | Code point | Translit | Name, reconstructed | Ætt | Sounds |
| --- | --- | --- | --- | --- | --- | --- |
| elder.fehu | ᚠ | U+16A0 | f | \*fehu | 1 | f |
| elder.uruz | ᚢ | U+16A2 | u | \*ūruz, uncertain | 1 | u |
| elder.thurisaz | ᚦ | U+16A6 | þ | \*þurisaz, uncertain | 1 | θ |
| elder.ansuz | ᚨ | U+16A8 | a | \*ansuz | 1 | a |
| elder.raido | ᚱ | U+16B1 | r | \*raidō | 1 | r |
| elder.kaunan | ᚲ | U+16B2 | k | \*kauną, uncertain | 1 | k |
| elder.gebo | ᚷ | U+16B7 | g | \*gebō | 1 | g |
| elder.wunjo | ᚹ | U+16B9 | w | \*wunjō | 1 | w |
| elder.hagalaz | ᚺ | U+16BA | h | \*hagalaz | 2 | x |
| elder.naudiz | ᚾ | U+16BE | n | \*naudiz | 2 | n |
| elder.isaz | ᛁ | U+16C1 | i | \*īsaz | 2 | i |
| elder.jera | ᛃ | U+16C3 | j | \*jēra- | 2 | j |
| elder.eihwaz | ᛇ | U+16C7 | ï | \*ī(h)waz or \*ē₂haz, uncertain | 2 | disputed |
| elder.pertho | ᛈ | U+16C8 | p | \*perþō, uncertain | 2 | p |
| elder.algiz | ᛉ | U+16C9 | z | \*algiz, uncertain | 2 | z |
| elder.sowilo | ᛊ | U+16CA | s | \*sōwilō | 2 | s |
| elder.tiwaz | ᛏ | U+16CF | t | \*tīwaz | 3 | t |
| elder.berkanan | ᛒ | U+16D2 | b | \*berkanan | 3 | b |
| elder.ehwaz | ᛖ | U+16D6 | e | \*ehwaz | 3 | e, ɛ |
| elder.mannaz | ᛗ | U+16D7 | m | \*mannaz | 3 | m |
| elder.laguz | ᛚ | U+16DA | l | \*laguz, uncertain | 3 | l |
| elder.ingwaz | ᛜ | U+16DC | ŋ | \*ingwaz | 3 | ŋ |
| elder.othala | ᛟ | U+16DF | o | \*ōþala- | 3 | o |
| elder.dagaz | ᛞ | U+16DE | d | \*dagaz | 3 | d |

- Row orders: `standard` (ætt 2 ending ï p z s, ætt 3 ending ŋ o d) and `kylver` (p before ï, d before o, as on the Kylver stone). Order is data, used for display and for the golden test of the Kylver row.
- First attestation: ï, p and ŋ are not attested in the earliest inscriptions, before about 400; the profile warns when a rendering for an early period uses them.
- Variant shapes in v0.1: `elder.hagalaz.double-bar` (ᚻ U+16BB, continental inscriptions; Scandinavian ones have the single-bar ᚺ) and `elder.ehwaz.pi` (the Π-shaped e usual before the 5th century, no code point). More variants arrive with the inscriptions corpus.
- Separators: ᛫ U+16EB, ᛬ U+16EC and ᛭ U+16ED, plus `:` and `·` as typed input.
- Rune meanings are out of scope until that open point is decided; names carry their language and source only.

## Phonology profiles

One per language and notation. v0.1 has `phonology/gem-pro.wiktionary.toml`. A profile does three things in order.

### Normalise

Unicode NFC, lower case, then a substitution table. Every substitution is logged in the trace. A character the profile cannot place is an `unmapped_input` error with its span.

| Input | Becomes | Why |
| --- | --- | --- |
| An asterisk at the start of a word | removed | reconstruction mark; the SDK shows the label instead |
| th | þ | typing substitute, only when the input has no þ (*proposed*) |
| ƕ | hw | Gothic letter some handbooks use for hw |
| ō̂ | ô | overlong o written with macron and circumflex |
| ē2 | ē₂ | typing substitute |
| A hyphen between elements | + | element boundary in compounds and name elements |

The list of handbook notations (Ringe, Kroonen and others) and how each maps is confirmed with the expert in SF-349. Search in the Lexicon folds accents anyway, so this table only matters for writing.

### Segment

Longest match first, from notation to sound and features.

| Notation | Sound | Features |
| --- | --- | --- |
| a | a | short |
| ā | a | long |
| ą | a | short, nasal |
| e | e | short |
| ē | ɛ | long |
| ē₂ | e | long |
| i, ī | i | short, long |
| į, į̄ | i | short nasal, long nasal |
| ō, ô | o | long, overlong |
| ǭ, ǫ̂ | o | long nasal, overlong nasal |
| u, ū | u | short, long |
| ų | u | short, nasal |
| þ | θ |  |
| hw | xʷ |  |
| kw | kʷ |  |
| gw | gʷ |  |
| h | x |  |
| f | f |  |
| p, t, k, b, d, g, s, z, m, n, l, r, j, w | same ID |  |
| space | # |  |
| + | + |  |

### Phonology rules

| ID | Rule | Why |
| --- | --- | --- |
| gem.gemination | Two identical consonants become one consonant with length long, covering both spans | scripts write geminates their own way; the sound layer keeps one fact |
| gem.velar-nasal | n before k, g, kʷ or gʷ becomes ŋ | /n/ assimilated to a following velar; Elder Futhark has a rune for ŋ |

## Orthography profiles

One per script and period, reused by every language written in it. v0.1 has `orthography/elder-futhark.early.toml`: Elder Futhark as used in inscriptions from the 2nd to the 5th century (*proposed* period). Its rules run in four stages: feature rules (length, nasality), cluster rules (ŋ, nasals before stops, labiovelars), the letter table, separators. The rules are listed under Spelling rules below.

## Transliteration profiles

One per script, `translit/elder-futhark.standard.toml`: each letter to its transliteration in the table above, separators ᛫ to `·`, ᛬ to `:`, ᛭ to `+`. ŋ is written ŋ, and ng is accepted on input; z is written z, and R is accepted on input, as some editions write it. The mapping is one to one, so transliteration round trips without loss.

## Pairings

`pairings.toml` joins one phonology profile, one orthography profile and one transliteration profile, with a basis and default options.

| Field | Value for v0.1 |
| --- | --- |
| id | `gem-pro.elder-futhark` |
| phonology | `gem-pro.wiktionary` |
| orthography | `elder-futhark.early` |
| transliteration | `elder-futhark.standard` |
| basis kind | `convention` (the other kind, `inscriptions`, is for a language and period that match the inscriptions, such as Proto-Norse) |
| defaults | no word separator, left to right, up to 4 alternatives |

Basis text returned with every rendering: "Proto-Germanic is reconstructed and was never written in runes. The oldest runic inscriptions are in early Northwest Germanic. This rendering writes the Proto-Germanic sounds with the sound values of the Elder Futhark and the spelling habits of inscriptions from the 2nd to the 5th century. It does not apply the sound changes that separate those inscriptions from Proto-Germanic, so a word can look different on a real object: Proto-Germanic \*hurną, horna on the Gallehus horn."

## Rule engine

One engine runs phonology and orthography rules. Patterns match segments, never raw text, so there are no regular expressions and no backtracking.

- A rule has an ID, a stage, an English note, a match (one to four segment patterns), optional left and right context, one action, a mode, a status, sources, examples and the version it arrived in.
- A segment pattern is a sound ID, a set of features, a letter ID, a boundary (`#`, `+`) or a list of alternatives.
- Actions: `set` features, `replace` with sounds or letters, `delete`, `insert_before`, `insert_after`.
- Rules run in file order. A rule finds all non-overlapping matches from left to right on the sequence as it stood before the rule, then applies them together.
- Modes: `always` rules always run. `default` rules run in the main rendering. `variant` rules are off in the main rendering. Alternatives switch default rules off and variant rules on, one at a time, then in pairs, in rule order, up to the alternatives limit, dropping duplicates.
- Status: `attested` (practice seen in inscriptions) or `convention` (a modern choice where inscriptions give no answer).
- Spans: each segment keeps the span of the input characters it comes from; a merged segment takes the union; a deleted segment leaves a trace entry with its span.
- After the last stage every segment must be a letter, a separator or a boundary. Anything else is an `unmapped_sound` error naming the profile, the sound and its span. The Lexicon builder renders every lemma and form, so a missing rule fails the data release, not an app.

## Writer

Steps: normalise, segment, phonology rules, orthography rules, letters to Unicode through the script table, transliteration, warnings, alternatives.

- Text is always in logical order. Direction (left to right, right to left, boustrophedon) is a hint for renderers, because Unicode has no mirrored rune forms.
- Separators: none, space, ᛫, ᛬ or ᛭ between words. The default comes from the pairing.
- Warnings: a letter not attested in the profile's period, a letter with a disputed value (ᛇ), an input substitution, a variant rule in the main rendering after options changed it.
- The engine does not decide attested or reconstructed. The SDK adds that label.

Example, \*hundaz "dog":

```txt
input      hundaz
sounds     x u n d a z
eld.nasal-stop (default)   n before d is not written
letters    ᚺ ᚢ ᛞ ᚨ ᛉ
runes      ᚺᚢᛞᚨᛉ   (hudaz)
alternative without eld.nasal-stop: ᚺᚢᚾᛞᚨᛉ (hundaz)
```

## Reader

Steps for each word, words split at separators and spaces:

1. Map each character to a letter of the script. An unknown character is an `unknown_character` error with its span.
2. Transliterate.
3. Compute the rune key and ask the Lexicon for exact hits.
4. Expand candidates by inverting the orthography: a vowel rune stands for the short, long, overlong and nasal vowel; a consonant rune for a single or a long consonant; an optional nasal before a stop; ᛜ for ŋ or ŋ plus g; ᚲᚹ for k plus w or kʷ. Inversion is derived from `set` and `replace` rules; a rule that cannot be inverted declares its `read` expansions in the TOML (*proposed*).
5. Invert the phonology back to the notation: long consonants to double letters, ŋ before a velar to n, features to diacritics.
6. Ask the Lexicon which candidates exist, then rank.

Ranking, highest first: rune key hit on an inscription reading, rune key hit on a lemma, rune key hit on a form, known candidate, unknown candidate. Ties break by prior (fewer inverted rules first), then by notation order. Expansion stops at 500 candidates per word; the result says when it stopped early.

Example, ᚺᛁᛚᛞᛁᛉ: transliteration hildiz; rune key hits \*hildiz (nominative singular) and \*hildīz (nominative and vocative plural, genitive singular), both from the entry for \*hildiz "battle".

## Rune keys

- A rune key is the base letters of a word after the default rules, variants mapped to their base letter, separators removed, written as `<orthography>@<major>:<transliteration>`, for example `elder-futhark.early@1:hildiz`.
- The Lexicon builder stores a key for every lemma and form, and for each alternative, so ᚺᚢᛞᚨᛉ and ᚺᚢᚾᛞᚨᛉ both find \*hundaz.
- If the pack was built with another major version of the orthography profile, the SDK skips the key lookup and the reader falls back to expansion.

## Rule packs

- `build.rs` compiles the TOML files into a binary rule pack with the authoring code and embeds it with `include_bytes!`.
- Format: magic `WURDARP\0`, format major and minor, content version (date plus counter, such as 2026.12.1), SHA-256 of the payload, payload encoded with postcard (*proposed*).
- `Alphabet::builtin()` decodes the embedded pack once. `Alphabet::from_rule_pack(bytes)` loads a newer one and rejects an unsupported major.
- Each profile carries its own version; the rule pack carries a content version. Both appear in every result.

# Interfaces

## Rust API

```rs
pub struct Alphabet { /* immutable, Send + Sync */ }

impl Alphabet {
    pub fn builtin() -> &'static Alphabet;
    pub fn from_rule_pack(bytes: &[u8]) -> Result<Alphabet, AlphabetError>;
    pub fn rule_pack_version(&self) -> &str;
    pub fn scripts(&self) -> &[ScriptInfo];
    pub fn pairings(&self) -> &[PairingInfo];
    pub fn write(&self, req: &WriteRequest) -> Result<Rendering, AlphabetError>;
    pub fn read(&self, req: &ReadRequest, lexicon: Option<&dyn Lexicon>) -> Result<Reading, AlphabetError>;
    pub fn transliterate(&self, script: &str, runes: &str) -> Result<String, AlphabetError>;
    pub fn from_transliteration(&self, script: &str, latin: &str) -> Result<String, AlphabetError>;
    pub fn rune_keys(&self, pairing: &str, text: &str) -> Result<Vec<RuneKey>, AlphabetError>;
}

pub struct WriteRequest<'a> {
    pub text: &'a str,
    pub pairing: &'a str,            // "gem-pro.elder-futhark"
    pub separator: Option<Separator>, // None means the pairing default
    pub direction: Option<Direction>,
    pub max_alternatives: u8,         // 0 to 16
    pub trace: bool,
}

pub struct Rendering {
    pub text: String,                 // Unicode runes, logical order
    pub transliteration: String,
    pub glyphs: Vec<Glyph>,
    pub alternatives: Vec<Alternative>,
    pub trace: Vec<TraceStep>,
    pub warnings: Vec<Warning>,
    pub pairing: PairingRef,          // ids and versions of all three profiles
    pub basis: Basis,                 // kind and text
    pub direction: Direction,
}

pub struct Glyph {
    pub letter: String,               // "elder.hagalaz"
    pub char: Option<char>,
    pub variant: Option<String>,
    pub input_span: Span,             // byte range in the caller's text
}

pub struct Alternative { pub text: String, pub transliteration: String, pub toggled: Vec<RuleToggle> }
pub struct TraceStep { pub stage: Stage, pub rule: String, pub note: String, pub before: String, pub after: String, pub span: Span }

pub struct ReadRequest<'a> {
    pub runes: &'a str,
    pub pairing: Option<&'a str>,     // None: transliteration only
    pub max_candidates: u8,           // 1 to 50
}

pub struct Reading { pub transliteration: String, pub words: Vec<WordReading>, pub warnings: Vec<Warning> }
pub struct WordReading { pub runes: String, pub transliteration: String, pub rune_key: RuneKey, pub candidates: Vec<Candidate>, pub truncated: bool }
pub struct Candidate { pub text: String, pub entry_id: Option<String>, pub detail: Option<String>, pub source: CandidateSource, pub score: u32, pub assumptions: Vec<String> }

pub trait Lexicon {
    /// Exact hits for a rune key built with the same orthography major version.
    fn by_rune_key(&self, key: &RuneKey) -> Vec<LexiconHit>;
    /// Which candidate spellings exist, folded the way the dictionary folds them.
    fn known(&self, language: &str, candidates: &[&str]) -> Vec<LexiconHit>;
}

pub struct LexiconHit { pub candidate: String, pub entry_id: String, pub detail: Option<String>, pub kind: HitKind, pub weight: u32 }
pub enum HitKind { InscriptionReading, Lemma, Form }
```

## File formats

Each file kind has a JSON Schema in `schemas/` and a `format_version`, 1 in v0.1. Examples:

```toml
# scripts/elder-futhark.toml
format_version = 1
id = "elder-futhark"
name = "Elder Futhark"

[[letter]]
id = "elder.hagalaz"
char = "ᚺ"
translit = "h"
sounds = ["x"]
aett = 2
names = [{ name = "*hagalaz", language = "gem-pro", source = "wikipedia-elder-futhark" }]
variants = [{ id = "elder.hagalaz.double-bar", char = "ᚻ", note = "Continental inscriptions" }]
```

```toml
# orthography/elder-futhark.early.toml
format_version = 1
id = "elder-futhark.early"
version = "1.0.0"
script = "elder-futhark"
period = { from = 150, to = 500 }

[[rule]]
id = "eld.nasal-stop"
stage = "cluster"
note = "A nasal directly before a stop is not written."
match = [{ manner = "nasal", place = ["labial", "dental", "alveolar"] }]
right = [{ manner = "stop" }]
action = "delete"
mode = "default"
status = "attested"
sources = ["jhsl-2015-0004", "rundata"]
examples = ["tune:witadahalaiban"]
```

```toml
# pairings.toml
[[pairing]]
id = "gem-pro.elder-futhark"
phonology = "gem-pro.wiktionary"
orthography = "elder-futhark.early"
transliteration = "elder-futhark.standard"
basis = { kind = "convention", text_id = "basis.gem-pro.elder-futhark" }
defaults = { separator = "none", direction = "ltr", max_alternatives = 4 }
```

`sources.toml` holds every source key with its full reference, so rules and letters cite keys, not free text.

## Errors

| Code | When | Data |
| --- | --- | --- |
| `unknown_pairing` | the pairing is not in the rule pack | id |
| `unknown_script` | the script is not in the rule pack | id |
| `empty_input` | nothing to write or read after normalisation |  |
| `input_too_long` | over a limit below | field, limit |
| `unmapped_input` | a character the phonology profile cannot segment | character, span |
| `unmapped_sound` | a sound with no rule to a letter | sound, span, profile |
| `unknown_character` | a character that is not a letter or separator of the script | character, span |
| `rule_pack` | bad magic, unsupported major, hash mismatch, decode failure | detail |

## Limits

| Limit | Value |
| --- | --- |
| Text to write | 256 characters, 32 words (*proposed*) |
| Runes to read | 64 runes per word, 16 words |
| Alternatives | default 4, at most 16 |
| Candidates returned per word | default 20, at most 50 |
| Candidates expanded per word | 500 |

# Spelling rules: Proto-Germanic in Elder Futhark

The rule table SF-349 asks for. Drafted from the sources below; every row stays *pending* until an expert has checked it. Rules run top to bottom.

| ID | Rule | Mode | Status | Sources | Example | Check |
| --- | --- | --- | --- | --- | --- | --- |
| eld.length | Long and overlong vowels are written like short ones | always | attested | JHSL 2015 (lina for līna) | \*tawidō as ᛏᚨᚹᛁᛞᛟ, tawido on the Gallehus horn | pending |
| eld.nasal-vowel | Nasal vowels are written like oral ones | always | attested | Gallehus horn (horna, final -ą written a) | \*swerdą as ᛊᚹᛖᚱᛞᚨ | pending |
| eld.geminate | A long (double) consonant is written once, sometimes even across a word boundary | always | attested | JHSL 2015 (fino for Finno) | \*mannaz as ᛗᚨᚾᚨᛉ | pending |
| `eld.ng` | ŋ, with or without a following g, is written ᛜ | default | attested from about 400 | Elder Futhark letter values; Kylver row | \*ingwaz as ᛁᛜᚹᚨᛉ | pending |
| `eld.ng-split` | ŋ written ᚾ and g written ᚷ | variant | to confirm | ᛜ is not attested before about 400, so earlier inscriptions wrote ŋ another way; source to find | \*ingwaz as ᛁᚾᚷᚹᚨᛉ | pending |
| eld.nasal-stop | m or n directly before a stop is not written | default | attested | JHSL 2015 (hudaz for hundaz); Tune stone witadahalaiban for witandahlaiban (Rundata) | \*hundaz as ᚺᚢᛞᚨᛉ | pending |
| eld.nasal-stop-written | The same nasal is written | variant | to confirm | inscriptions to choose | \*hundaz as ᚺᚢᚾᛞᚨᛉ | pending |
| eld.labiovelar | kʷ, gʷ and xʷ are written with two runes: ᚲᚹ, ᚷᚹ, ᚺᚹ | always | convention | no single rune exists; inscriptions to confirm | \*hwat as ᚺᚹᚨᛏ | pending |
| eld.diphthong | ai, au, eu and iu are written with two runes | always | attested | Tune stone hlaiban (Rundata) | \*hlaibaz as ᚺᛚᚨᛁᛒᚨᛉ | pending |
| eld.e1 | ē (ē₁) is written ᛖ | always | convention | Northwest Germanic had ā here; the Proto-Germanic form is written as reconstructed (to confirm) | \*mēkijaz as ᛗᛖᚲᛁᛃᚨᛉ | pending |
| eld.e2 | ē₂ is written ᛖ | default | convention | value of ᛇ disputed | ᛖ | pending |
| eld.e2-eihwaz | ē₂ written ᛇ | variant | convention | rune name \*ē₂haz in one reconstruction | ᛇ | pending |
| eld.z | z is written ᛉ; it never starts a word | always | attested | Gallehus horn hlewagastiz | \*hildiz as ᚺᛁᛚᛞᛁᛉ | pending |
| eld.letters | Every other sound goes to its rune by the letter table (θ ᚦ, x ᚺ, f ᚠ, b ᛒ, d ᛞ, g ᚷ, o ᛟ, ɛ and e ᛖ) | always | attested | letter table | \*þurisaz as ᚦᚢᚱᛁᛊᚨᛉ | pending |
| eld.separator | Words run together by default; ᛫, ᛬, ᛭ or a space on request | default | attested | both occur: Tune stone runs words together, the Gallehus horn uses dividers | ek hlewagastiz | pending |
| eld.direction | Left to right by default; right to left and boustrophedon on request | default | attested | both directions and boustrophedon occur | n/a | pending |

Not generated in v0.1, with the reason recorded:

- Inserted (anaptyctic) vowels, as in worahto for worhtō on the Tune stone. Reading them is planned with the inscriptions corpus.
- Sound changes between Proto-Germanic and the inscriptions, such as ē₁ to ā and u to o before a (horna for \*hurną). They belong to a Proto-Norse phonology profile, not to the orthography.
- Bind runes. They are ligatures without code points and stay out until the glyph set decision.

# Flows

## Write a word

```mermaid
sequenceDiagram
  autonumber
  participant C as Caller (SDK)
  participant W as Writer
  participant P as Phonology profile
  participant O as Orthography profile
  participant S as Script table
  C->>W: write hundaz, pairing gem-pro.elder-futhark
  W->>P: Normalise and segment
  P-->>W: x u n d a z with spans
  W->>P: Phonology rules
  P-->>W: Unchanged
  W->>O: Orthography rules, main rendering
  O-->>W: Letters with eld.nasal-stop applied
  W->>O: Alternatives with default and variant rules toggled
  O-->>W: One alternative with the nasal written
  W->>S: Letters to Unicode and transliteration
  S-->>W: ᚺᚢᛞᚨᛉ, hudaz
  W-->>C: Rendering with trace, alternatives, warnings, basis
```

1. The SDK asks the writer to render \*hundaz with the Proto-Germanic pairing.
2. The phonology profile normalises the text and segments it into sounds, each with its span.
3. Six sounds come back.
4. Phonology rules run; none applies.
5. Nothing changes.
6. Orthography rules run for the main rendering.
7. eld.nasal-stop drops the n before d.
8. The writer reruns the orthography with default and variant rules toggled.
9. One distinct alternative keeps the n.
10. The script table gives Unicode and the transliteration.
11. ᚺᚢᛞᚨᛉ and hudaz come back.
12. The SDK gets the rendering with the trace, the alternative ᚺᚢᚾᛞᚨᛉ, warnings and the basis text.

## Read runes

```mermaid
sequenceDiagram
  autonumber
  participant C as Caller (SDK)
  participant R as Reader
  participant S as Script table
  participant L as Lexicon (SDK)
  C->>R: read ᚺᛁᛚᛞᛁᛉ, pairing gem-pro.elder-futhark
  R->>S: Characters to letters
  S-->>R: Letters and transliteration hildiz
  R->>L: by_rune_key elder-futhark.early@1:hildiz
  L-->>R: hildiz lemma, hildīz forms
  R->>R: Expand candidates by inverting the rules
  R->>L: known for unmatched candidates
  L-->>R: Hits with weights
  R->>R: Rank, cap, record assumptions
  R-->>C: Reading with ranked candidates
```

1. The SDK asks the reader to read six runes with the Proto-Germanic pairing.
2. Each character is mapped to a letter of the script.
3. The letters and the transliteration come back.
4. The reader asks the Lexicon for the rune key.
5. The lemma \*hildiz and the form \*hildīz match.
6. The reader expands further candidates by inverting the orthography and phonology rules.
7. It asks which of them exist.
8. Known ones return with weights.
9. The reader ranks, caps and records which inverted rules each candidate assumes.
10. The SDK gets the transliteration and the ranked candidates.

## Rule change

The rule change flow on the architecture page applies: a pull request changes a profile with sources, CI runs schemas, unit tests, golden tests and vectors, posts the list of renderings that change, and a merge releases a new profile version.

# Infrastructure

## Repository

```txt
wurda-alphabet/
  Cargo.toml
  build.rs                  compiles data/ into the rule pack
  src/
    lib.rs  sounds.rs  script.rs  rules.rs  phonology.rs  orthography.rs
    writer.rs  reader.rs  translit.rs  runekey.rs  rulepack.rs
    authoring/              TOML loading, schema checks, compiler (feature "authoring")
  data/
    sounds.toml  pairings.toml  sources.toml  basis.toml
    scripts/elder-futhark.toml
    phonology/gem-pro.wiktionary.toml
    orthography/elder-futhark.early.toml
    translit/elder-futhark.standard.toml
  schemas/                  JSON Schemas, one per file kind
  tests/golden/             inscription golden tests
  tests/vectors/            conformance vectors
  benches/
```

## Delivery

- Crate `wurda-alphabet` on [crates.io](http://crates.io); Andrew publishes.
- Rule pack as a release asset with a minisign signature from MS3, for updates without an app release.
- Dependencies kept small: serde, postcard, unicode-normalization; toml and a JSON Schema validator only under `authoring`. cargo-deny and cargo-audit in CI.

# Security

- Rule packs are data. No rule can run code, and patterns match segments, so there is no regular expression engine to attack.
- Every limit above is enforced before work starts; expansion is capped per word.
- Fuzzing of normalisation, the reader and the rule pack decoder with cargo-fuzz (*proposed*).
- A rule pack loaded at run time passes its hash check; signature checks happen in the SDK before it reaches the engine.

# Testing and acceptance

| Component | Accepted when |
| --- | --- |
| Rule pack | Bad magic, unsupported major, wrong hash and truncated payloads are rejected; the built-in pack loads in under 5 ms |
| Schemas | Every data file validates; a broken sample fails with a readable message |
| Phonology | Every Proto-Germanic lemma and form in the pack segments without `unmapped_input` (run by the Lexicon builder) |
| Orthography | Every lemma and form renders without `unmapped_sound`; the golden tests pass |
| Writer | Spans cover every input character; alternatives are distinct and in a stable order |
| Transliteration | Letters to Latin to letters is the identity for every letter and separator |
| Reader | Reading any rendering returns its source among the candidates (property test over all lemmas); caps hold |
| Determinism | Conformance vectors are identical on Linux, macOS, Windows and wasm32 in Node |
| Budgets | Size and speed budgets hold in CI |

## Golden tests

Write tests give the source's normalised reading as a sound sequence and check the orthography profile alone, which the shared sound layer makes possible. Read tests start from the runes. Rundata signa marked "to fill" are added when the tests are written.

| Inscription | Rundata | Date | Runes or transliteration | Tests |
| --- | --- | --- | --- | --- |
| Vimose comb | DR 207 | about 160 | ᚺᚨᚱᛃᚨ, harja | write, read, transliterate |
| Gallehus horn | to fill | early 5th century | ᛖᚲ ᚺᛚᛖᚹᚨᚷᚨᛊᛏᛁᛉ ᚺᛟᛚᛏᛁᛃᚨᛉ ᚺᛟᚱᚾᚨ ᛏᚨᚹᛁᛞᛟ | write each word from the reading; read; transliterate with dividers |
| Kylver stone | to fill | about 400 | f u þ a r k g w h n i j p ï z s t b e m l ŋ d o | transliteration and the Kylver row order |
| Tune stone | to fill | about 200 to 450 | witadahalaiban, hlaiban | eld.nasal-stop and eld.diphthong pass; the inserted vowel is recorded as known variation |

# Timeline

Tasks under SF-357, in order. Each ends at a gate.

| Task | Scope | Gate |
| --- | --- | --- |
| [SF-361](https://linear.app/felag/issue/SF-361) | Formats, schemas, rule pack compiler and loader | Samples validate; rule pack round trips |
| [SF-362](https://linear.app/felag/issue/SF-362) | Sound inventory and the Elder Futhark script file | All 24 letters with sources; schema passes |
| [SF-363](https://linear.app/felag/issue/SF-363) | Transliteration profile | Round trip property test passes |
| [SF-364](https://linear.app/felag/issue/SF-364) | Proto-Germanic phonology profile: normalise, segment, rules | Every lemma in the kaikki extract segments |
| [SF-365](https://linear.app/felag/issue/SF-365) | Rule engine with modes, spans and trace | Unit tests for every action and mode |
| [SF-366](https://linear.app/felag/issue/SF-366) | Orthography profile and writer, after SF-349 | Spelling table implemented; examples above render |
| [SF-367](https://linear.app/felag/issue/SF-367) | Reader, rune keys, Lexicon interface | Property test passes; caps hold |
| [SF-368](https://linear.app/felag/issue/SF-368) | Golden tests | Four inscriptions pass in both directions |

# Sources

- "Runology and historical sociolinguistics: On runic writing and its social history in the first millennium", Journal of Historical Sociolinguistics, De Gruyter Mouton, 2015, doi 10.1515/jhsl-2015-0004 (key `jhsl-2015-0004`).
- Rundata, the Scandinavian Runic-text Database, Uppsala University (key `rundata`).
- Michael P. Barnes, Runes: A Handbook, Boydell, 2012 (key `barnes-2012`), for the expert check.
- Elmer H. Antonsen, A Concise Grammar of the Older Runic Inscriptions, Niemeyer, 1975 (key `antonsen-1975`), for the expert check.
- Wolfgang Krause and Herbert Jankuhn, Die Runeninschriften im älteren Futhark, 1966 (key `kj`), the KJ numbers.
- Wikipedia, Elder Futhark, Haglaz and Eihwaz, for the letter table until handbook references replace them.
- The Unicode Standard, Runic block U+16A0 to U+16FF.

# Open points

- Default for a nasal before a stop: left out, as the inscriptions mostly do, or written, which is easier to read.
- Period bounds of `elder-futhark.early`, and whether a 6th to 8th century profile is needed.
- The sound value of ᛇ, and whether ē₂ should ever default to it.
- The list of handbook notations accepted as input.
- postcard as the rule pack encoding, and the rune key format.
- Whether the reader should learn inserted vowels before the inscriptions corpus arrives.
