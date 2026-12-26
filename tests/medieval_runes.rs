//! Integration tests for medieval (dotted) runes, regional conventions, and non-regression.

use std::collections::BTreeMap;

use wurda_alphabet::{
    Alphabet, HitKind, Lexicon, LexiconHit, ReadRequest, Rendering, RuneKey, Separator,
    WriteRequest,
};

struct MockOldNorseLexicon {
    known_words: BTreeMap<String, Vec<LexiconHit>>,
}

impl MockOldNorseLexicon {
    fn from_words(words: &[&str]) -> Self {
        let mut known_words: BTreeMap<String, Vec<LexiconHit>> = BTreeMap::new();
        for w in words {
            known_words
                .entry(w.to_lowercase())
                .or_default()
                .push(LexiconHit {
                    candidate: (*w).to_owned(),
                    entry_id: format!("non/{}", w.to_lowercase()),
                    detail: None,
                    kind: HitKind::Lemma,
                    weight: 100,
                });
        }
        Self { known_words }
    }
}

impl Lexicon for MockOldNorseLexicon {
    fn by_rune_key(&self, _key: &RuneKey) -> Vec<LexiconHit> {
        Vec::new()
    }

    fn known(&self, language: &str, candidates: &[&str]) -> Vec<LexiconHit> {
        if language != "non" {
            return Vec::new();
        }
        let mut out = Vec::new();
        for cand in candidates {
            if let Some(hits) = self.known_words.get(&cand.to_lowercase()) {
                out.extend(hits.iter().cloned());
            }
        }
        out
    }
}

fn map_dk_se(text: &str) -> String {
    text.chars()
        .map(|ch| match ch {
            's' => 'c',
            'c' => 's',
            'y' => 'Y',
            'R' => 'y',
            other => other,
        })
        .collect()
}

fn map_maeshowe(text: &str) -> String {
    text.chars()
        .map(|ch| match ch {
            'ø' => 'o',
            'ô' => 'ø',
            other => other,
        })
        .collect()
}

fn write_word(alpha: &Alphabet, word: &str, pairing: &str, max_alternatives: u8) -> Rendering {
    alpha
        .write(&WriteRequest {
            text: word,
            pairing,
            separator: Some(Separator::None),
            direction: None,
            max_alternatives,
            trace: true,
        })
        .unwrap_or_else(|e| panic!("write({word}, {pairing}) failed: {e}"))
}

#[test]
fn medieval_runes_pairing_is_after_younger_futhark_and_has_own_key_family() {
    let alpha = Alphabet::builtin();
    let pairings = alpha.pairings();
    let ids: Vec<&str> = pairings.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids[0], "gem-pro.elder-futhark");
    assert_eq!(ids[1], "non.younger-futhark.long-branch");
    assert_eq!(ids[2], "non.younger-futhark.short-twig");
    assert_eq!(ids[3], "non.younger-futhark.staveless");
    assert_eq!(ids[4], "non.medieval-runes");

    let med = alpha
        .orthography_profiles()
        .iter()
        .find(|p| p.id == "medieval-runes")
        .expect("medieval profile");
    assert_eq!(med.key_family.as_deref(), Some("medieval-runes"));
    let yf = alpha
        .orthography_profiles()
        .iter()
        .find(|p| p.id == "younger-futhark.long-branch")
        .expect("yf profile");
    assert_eq!(yf.key_family.as_deref(), Some("younger-futhark"));
}

#[test]
fn medieval_runes_write_core_words_and_read_back() {
    let alpha = Alphabet::builtin();
    let lex = MockOldNorseLexicon::from_words(&[
        "ulfr", "konungr", "dagr", "drepa", "yfir", "œx", "systir",
    ]);
    let cases = [
        ("ulfr", "ᚢᛚᚠᚱ"),
        ("konungr", "ᚴᚮᚿᚢᚿᚵᚱ"),
        ("dagr", "ᛑᛆᚵᚱ"),
        ("drepa", "ᛑᚱᛂᛔᛆ"),
        ("yfir", "ᛦᚠᛁᚱ"),
        ("œx", "ᚯᚴᛌ"),
        ("systir", "ᛌᛦᛌᛏᛁᚱ"),
    ];
    for (word, expected_runes) in cases {
        let written = write_word(alpha, word, "non.medieval-runes", 8);
        assert_eq!(
            written.text, expected_runes,
            "medieval runes mismatch for {word}"
        );
        let read = alpha
            .read(
                &ReadRequest::new(&written.text, Some("non.medieval-runes")),
                Some(&lex),
            )
            .unwrap_or_else(|e| panic!("read {} failed: {e}", written.text));
        assert!(
            !read.transliteration.is_empty(),
            "empty transliteration for {word}"
        );
        assert!(
            !read.words.is_empty() && !read.words[0].candidates.is_empty(),
            "expected read candidates for {word} ({}): {:?}",
            written.text,
            read.words
        );
    }
}

#[test]
fn eth_dotted_only_applies_non_initially() {
    let alpha = Alphabet::builtin();

    let initial = write_word(alpha, "þenna", "non.medieval-runes", 16);
    assert!(!initial.text.contains('ᚧ'), "initial þ must be ᚦ");
    assert!(
        initial
            .alternatives
            .iter()
            .all(|alt| !alt.text.contains('ᚧ')),
        "initial þ must not offer dotted ᚧ in alternatives: {:?}",
        initial.alternatives
    );

    let medial = write_word(alpha, "faðir", "non.medieval-runes", 16);
    assert_eq!(medial.text, "ᚠᛆᚦᛁᚱ");
    assert!(
        medial.alternatives.iter().any(|alt| alt.text == "ᚠᛆᚧᛁᚱ"),
        "medial ð should offer dotted ᚧ alternative: {:?}",
        medial.alternatives
    );
}

#[test]
fn medieval_runes_read_returns_multiple_candidates_for_ambiguous_runes() {
    let alpha = Alphabet::builtin();
    let lex = MockOldNorseLexicon::from_words(&[
        "konungr", "gul", "kol", "taka", "daga", "búa", "púa", "er", "ær", "ar",
    ]);
    // Check that bare ambiguous runes produce multiple raw readings/candidates.
    let read_u = alpha
        .read(
            &ReadRequest::new("ᚢ", Some("non.medieval-runes")),
            Some(&lex),
        )
        .expect("read u");
    assert!(
        read_u.transliteration.contains('u'),
        "translit for ᚢ: {}",
        read_u.transliteration
    );
    let read_kd = alpha
        .read(&ReadRequest::new("ᚴᛆ", Some("non.medieval-runes")), None)
        .expect("read ka");
    assert!(
        read_kd.words[0].candidates.len() >= 2,
        "expected multiple candidates for ambiguous ᚴᛆ, got {:?}",
        read_kd.words[0].candidates
    );
    let read_tb = alpha
        .read(&ReadRequest::new("ᛏᛒ", Some("non.medieval-runes")), None)
        .expect("read tb");
    assert!(
        read_tb.words[0].candidates.len() >= 2,
        "expected multiple candidates for ambiguous ᛏᛒ, got {:?}",
        read_tb.words[0].candidates
    );
    let read_ae = alpha
        .read(&ReadRequest::new("ᛅ", Some("non.medieval-runes")), None)
        .expect("read ae");
    assert!(
        read_ae.words[0].candidates.len() >= 2,
        "expected multiple candidates for ambiguous ᛅ, got {:?}",
        read_ae.words[0].candidates
    );
    let read_i = alpha
        .read(&ReadRequest::new("ᛁ", Some("non.medieval-runes")), None)
        .expect("read i");
    assert!(
        read_i.words[0].candidates.len() >= 2,
        "expected multiple candidates for ambiguous ᛁ, got {:?}",
        read_i.words[0].candidates
    );
}

#[test]
fn medieval_runes_golden_regional_inscriptions() {
    let alpha = Alphabet::builtin();

    // Norwegian base convention (s=ᛌ, c=ᛋ, y=ᛦ, Y=ᚤ, o=ᚮ, ø=ᚯ).
    assert_eq!(
        alpha
            .from_transliteration_lenient("medieval-runes", "syYcoø")
            .unwrap(),
        "ᛌᛦᚤᛋᚮᚯ"
    );

    // Bryggen, Bergen (N B184): "fanabælti iok biacku þina" (c = long s ᛋ).
    let bryggen = alpha
        .from_transliteration_lenient("medieval-runes", "fanabælti iok biacku þina")
        .unwrap();
    assert_eq!(bryggen, "ᚠᛆᚿᛆᛒᛅᛚᛏᛁ ᛁᚮᚴ ᛒᛁᛆᛋᚴᚢ ᚦᛁᚿᛆ");

    // Greenland (GR 9, Herjolfsnes cross): both Y (ᚤ) and y (ᛦ).
    let greenland = alpha
        .from_transliteration_lenient(
            "medieval-runes",
            "þurlibr korþi krYs tana til lufs ok tyrkunar kYþi",
        )
        .unwrap();
    assert!(
        greenland.contains("ᚴᚱᚤᛌ"),
        "expected dotted u for krYs: {greenland}"
    );
    assert!(
        greenland.contains("ᛏᛦᚱᚴᚢᚿᛆᚱ"),
        "expected ýr for tyrkunar: {greenland}"
    );
    assert!(
        greenland.contains("ᚴᚤᚦᛁ"),
        "expected dotted u for kYþi: {greenland}"
    );

    // Danish (DR 74, Vejerslev gravestone): standard convention (s=ᛋ, R=ᛦ).
    let danish = alpha
        .from_transliteration_lenient(
            "medieval-runes",
            &map_dk_se("iuar hio runa þesa Rvær skalmi broþær sin"),
        )
        .unwrap();
    assert_eq!(danish, "ᛁᚢᛆᚱ ᚼᛁᚮ ᚱᚢᚿᛆ ᚦᛂᛋᛆ ᛦᚡᛅᚱ ᛋᚴᛆᛚᛘᛁ ᛒᚱᚮᚦᛅᚱ ᛋᛁᚿ");

    // Swedish church (Sm 54, Södra Unnaryd gravestone): standard convention (s=ᛋ, R=ᛦ).
    let swedish = alpha
        .from_transliteration_lenient(
            "medieval-runes",
            &map_dk_se("guþ gøme igibrRhtson sial knutær hiar likær"),
        )
        .unwrap();
    assert!(
        swedish.contains("ᛁᚵᛁᛒᚱᛦᚼᛏᛋᚮᚿ"),
        "expected ᛦ for R and ᛋ for s: {swedish}"
    );

    // Maeshowe, Orkney (Or Barnes4): Norwegian base with ø (ᚮ) and ô (ᚯ) swapped.
    let maeshowe = alpha
        .from_transliteration_lenient(
            "medieval-runes",
            &map_maeshowe(
                "þat man sat er ek sæhe at fe uar ført a brot þrim notom uar fe brôt ført",
            ),
        )
        .unwrap();
    assert!(
        maeshowe.contains("ᚠᚮᚱᛏ"),
        "Maeshowe ø must map to ᚮ: {maeshowe}"
    );
    assert!(
        maeshowe.contains("ᛒᚱᚯᛏ"),
        "Maeshowe ô must map to ᚯ: {maeshowe}"
    );
}

#[test]
fn elder_futhark_and_younger_futhark_outputs_unchanged() {
    let alpha = Alphabet::builtin();

    assert_eq!(
        write_word(alpha, "harjaz", "gem-pro.elder-futhark", 4).text,
        "ᚺᚨᚱᛃᚨᛉ"
    );
    assert_eq!(
        write_word(alpha, "ulfr", "non.younger-futhark.long-branch", 4).text,
        "ᚢᛚᚠᚱ"
    );
    assert_eq!(
        write_word(alpha, "ulfar", "non.younger-futhark.long-branch", 4).text,
        "ᚢᛚᚠᛅᚱ"
    );
    assert_eq!(
        write_word(alpha, "konungr", "non.younger-futhark.long-branch", 4).text,
        "ᚴᚢᚾᚢᚴᚱ"
    );
    assert_eq!(
        write_word(alpha, "ulfr", "non.younger-futhark.short-twig", 4).text,
        "ᚢᛚᚠᚱ"
    );
    assert_eq!(
        write_word(alpha, "ulfar", "non.younger-futhark.short-twig", 4).text,
        "ᚢᛚᚠᛆᚱ"
    );
    assert_eq!(
        write_word(alpha, "konungr", "non.younger-futhark.short-twig", 4).text,
        "ᚴᚢᚿᚢᚴᚱ"
    );
    assert_eq!(
        write_word(alpha, "ulfr", "non.younger-futhark.staveless", 4).text,
        "ᚢᛚᚠᚱ"
    );
    assert_eq!(
        write_word(alpha, "ulfar", "non.younger-futhark.staveless", 4).text,
        "ᚢᛚᚠᛆᚱ"
    );
    assert_eq!(
        write_word(alpha, "konungr", "non.younger-futhark.staveless", 4).text,
        "ᚴᚢᚿᚢᚴᚱ"
    );
}
