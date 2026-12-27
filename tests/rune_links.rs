use std::collections::BTreeSet;
use wurda_alphabet::{Alphabet, RuneLinkDirection, RuneLinkKind};

#[test]
fn rune_names_include_descriptions_and_uncertainties() {
    let alpha = Alphabet::builtin();
    let find_letter = |script_id: &str, letter_id: &str| {
        alpha
            .scripts()
            .iter()
            .find(|s| s.id == script_id)
            .unwrap()
            .letters
            .iter()
            .find(|l| l.id == letter_id)
            .unwrap()
    };

    // Description entries flagged as description = true
    let desc_cases = [
        ("medieval-runes", "med.ae", "æ"),
        ("medieval-runes", "med.oe", "ø"),
        ("medieval-runes", "med.s-long", "sól (long-branch)"),
        ("medieval-runes", "med.n-long", "nauðr (double-sided)"),
        ("medieval-runes", "med.eng", "G (medieval)"),
        ("anglo-frisian-futhorc", "fu.cealc", "cealc"),
    ];
    for (script_id, letter_id, expected_name) in desc_cases {
        let letter = find_letter(script_id, letter_id);
        assert!(
            letter
                .names
                .iter()
                .any(|n| n.name == expected_name && n.description),
            "expected description=true for {letter_id} ({expected_name}), got {:?}",
            letter.names
        );
    }

    // Historical rune names must NOT be marked description
    for (script_id, letter_id) in [
        ("elder-futhark", "elder.fehu"),
        ("elder-futhark", "elder.pertho"),
        ("elder-futhark", "elder.eihwaz"),
        ("younger-futhark.long-branch", "yf-lb.fe"),
        ("medieval-runes", "med.fe"),
        ("anglo-frisian-futhorc", "fu.feoh"),
    ] {
        let letter = find_letter(script_id, letter_id);
        assert!(
            letter.names.iter().all(|n| !n.description),
            "unexpected description=true on historical name for {letter_id}: {:?}",
            letter.names
        );
    }

    // pertho marked uncertain
    let pertho = find_letter("elder-futhark", "elder.pertho");
    assert!(
        pertho
            .names
            .iter()
            .any(|n| n.name == "*perþō" && n.uncertain)
    );

    // eihwaz returns both *ī(h)waz and *ē₂haz
    let eihwaz = find_letter("elder-futhark", "elder.eihwaz");
    let eihwaz_names: BTreeSet<&str> = eihwaz.names.iter().map(|n| n.name.as_str()).collect();
    assert!(eihwaz_names.contains("*ī(h)waz"));
    assert!(eihwaz_names.contains("*ē₂haz"));
    assert!(eihwaz.names.iter().all(|n| n.uncertain));
}

#[test]
fn rune_links_cover_required_cases_bidirectionally() {
    let alpha = Alphabet::builtin();

    // 1. ᚠ has partners in Younger Futhark and Anglo-Saxon futhorc, and yf-lb.fe links all three Younger rows + medieval
    let fehu = alpha.rune_links("elder.fehu");
    assert!(
        fehu.iter()
            .any(|l| l.letter_id == "yf-lb.fe" && l.kind == RuneLinkKind::Same)
    );
    assert!(
        fehu.iter()
            .any(|l| l.letter_id == "fu.feoh" && l.kind == RuneLinkKind::Same)
    );

    let yf_fe = alpha.rune_links("yf-lb.fe");
    assert!(yf_fe.iter().any(|l| l.letter_id == "elder.fehu"
        && l.kind == RuneLinkKind::Same
        && l.direction == RuneLinkDirection::Incoming));
    assert!(
        yf_fe
            .iter()
            .any(|l| l.letter_id == "yf-st.fe" && l.kind == RuneLinkKind::Same)
    );
    assert!(
        yf_fe
            .iter()
            .any(|l| l.letter_id == "yf-sl.fe" && l.kind == RuneLinkKind::Same)
    );
    assert!(
        yf_fe
            .iter()
            .any(|l| l.letter_id == "med.fe" && l.kind == RuneLinkKind::Same)
    );

    // 2. ᚨ split: Younger áss (same), Anglo-Saxon ōs (name), æsċ (sign), āc (derived)
    let ansuz = alpha.rune_links("elder.ansuz");
    assert!(
        ansuz
            .iter()
            .any(|l| l.letter_id == "yf-lb.ass" && l.kind == RuneLinkKind::Same)
    );
    assert!(
        ansuz
            .iter()
            .any(|l| l.letter_id == "fu.os" && l.kind == RuneLinkKind::Name)
    );
    assert!(
        ansuz
            .iter()
            .any(|l| l.letter_id == "fu.aesc" && l.kind == RuneLinkKind::Sign)
    );
    assert!(ansuz.iter().any(|l| l.letter_id == "fu.ac"
        && l.kind == RuneLinkKind::Derived
        && l.direction == RuneLinkDirection::Incoming));

    let ac = alpha.rune_links("fu.ac");
    assert!(ac.iter().any(|l| l.letter_id == "elder.ansuz"
        && l.kind == RuneLinkKind::Derived
        && l.direction == RuneLinkDirection::Outgoing));

    // 3. Crossing of ᛇ (*ī(h)waz), ᛉ (*algiz), and ᛦ (ýr)
    let eihwaz = alpha.rune_links("elder.eihwaz");
    assert!(
        eihwaz
            .iter()
            .any(|l| l.letter_id == "fu.eoh" && l.kind == RuneLinkKind::Same)
    );
    assert!(
        eihwaz
            .iter()
            .any(|l| l.letter_id == "yf-lb.yr" && l.kind == RuneLinkKind::Name)
    );

    let algiz = alpha.rune_links("elder.algiz");
    assert!(
        algiz
            .iter()
            .any(|l| l.letter_id == "fu.eolhx" && l.kind == RuneLinkKind::Same)
    );
    assert!(
        algiz
            .iter()
            .any(|l| l.letter_id == "yf-lb.yr" && l.kind == RuneLinkKind::Sign)
    );

    let yr = alpha.rune_links("yf-lb.yr");
    assert!(
        yr.iter()
            .any(|l| l.letter_id == "elder.eihwaz" && l.kind == RuneLinkKind::Name)
    );
    assert!(
        yr.iter()
            .any(|l| l.letter_id == "elder.algiz" && l.kind == RuneLinkKind::Sign)
    );
    assert!(
        yr.iter()
            .any(|l| l.letter_id == "med.yr" && l.kind == RuneLinkKind::Same)
    );

    // 4. ᛞ has Anglo-Saxon partner only, NO Younger or medieval partner
    let dagaz = alpha.rune_links("elder.dagaz");
    assert!(
        dagaz
            .iter()
            .any(|l| l.letter_id == "fu.daeg" && l.kind == RuneLinkKind::Same)
    );
    assert!(dagaz.iter().all(|l| !l.script_id.starts_with("younger-futhark") && l.script_id != "medieval-runes"));

    // 5. ᛠ has no Elder partner (and no unsupported derivation links)
    let ear = alpha.rune_links("fu.ear");
    assert!(ear.iter().all(|l| l.script_id != "elder-futhark"));

    // 6. All 16 Younger runes are mutually linked across lb/st/sl and linked to medieval
    let younger_lb = alpha
        .scripts()
        .iter()
        .find(|s| s.id == "younger-futhark.long-branch")
        .unwrap();
    assert_eq!(younger_lb.letters.len(), 16);
    for l in &younger_lb.letters {
        let links = alpha.rune_links(&l.id);
        assert!(
            links.iter().any(
                |r| r.script_id == "younger-futhark.short-twig" && r.kind == RuneLinkKind::Same
            ),
            "missing short-twig link for {}",
            l.id
        );
        assert!(
            links.iter().any(|r| r.script_id == "younger-futhark.staveless" && r.kind == RuneLinkKind::Same),
            "missing staveless link for {}",
            l.id
        );
        assert!(
            links
                .iter()
                .any(|r| r.script_id == "medieval-runes" && r.kind == RuneLinkKind::Same),
            "missing medieval link for {}",
            l.id
        );
    }

    // 7. Symmetry check across every link
    for def in alpha.all_rune_links() {
        assert!(
            alpha
                .rune_links(&def.from)
                .iter()
                .any(|r| r.letter_id == def.to && r.kind == def.kind)
        );
        assert!(
            alpha
                .rune_links(&def.to)
                .iter()
                .any(|r| r.letter_id == def.from && r.kind == def.kind)
        );
    }
}

#[cfg(feature = "authoring")]
#[test]
fn rune_links_validation_rejects_bad_links() {
    use wurda_alphabet::authoring::{
        AuthoringErrorKind, AuthoringInputs, compile_rule_pack_from_inputs_with_links,
    };

    let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data");
    let read = |rel: &str| std::fs::read_to_string(data.join(rel)).unwrap();
    let read_dir = |sub: &str| -> Vec<(String, String)> {
        let mut entries: Vec<_> = std::fs::read_dir(data.join(sub))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("toml"))
            .collect();
        entries.sort();
        entries
            .into_iter()
            .map(|p| {
                let name = format!("{sub}/{}", p.file_name().unwrap().to_str().unwrap());
                let src = std::fs::read_to_string(&p).unwrap();
                (name, src)
            })
            .collect()
    };
    let sources = read("sources.toml");
    let basis = read("basis.toml");
    let sounds = read("sounds.toml");
    let pairings = read("pairings.toml");
    let scripts = read_dir("scripts");
    let phonology = read_dir("phonology");
    let orthography = read_dir("orthography");
    let translit = read_dir("translit");
    fn as_refs(v: &[(String, String)]) -> Vec<(&str, &str)> {
        v.iter().map(|(k, s)| (k.as_str(), s.as_str())).collect()
    }
    let script_refs = as_refs(&scripts);
    let phon_refs = as_refs(&phonology);
    let ortho_refs = as_refs(&orthography);
    let translit_refs = as_refs(&translit);
    let inputs = AuthoringInputs {
        sources: ("sources.toml", &sources),
        basis: ("basis.toml", &basis),
        sounds: ("sounds.toml", &sounds),
        pairings: ("pairings.toml", &pairings),
        scripts: &script_refs,
        phonology: &phon_refs,
        orthography: &ortho_refs,
        transliteration: &translit_refs,
    };

    // Unknown letter id
    let err = compile_rule_pack_from_inputs_with_links(
        "2026.12.13",
        &inputs,
        Some(("rune-links.toml", "format_version = 1\n[[link]]\nfrom = \"elder.fehu\"\nto = \"elder.missing\"\nkind = \"same\"\nsources = [\"unicode-runic\"]\n")),
    )
    .unwrap_err();
    assert_eq!(err.kind, AuthoringErrorKind::Integrity);

    // Self-link
    let err = compile_rule_pack_from_inputs_with_links(
        "2026.12.13",
        &inputs,
        Some(("rune-links.toml", "format_version = 1\n[[link]]\nfrom = \"elder.fehu\"\nto = \"elder.fehu\"\nkind = \"same\"\nsources = [\"unicode-runic\"]\n")),
    )
    .unwrap_err();
    assert_eq!(err.kind, AuthoringErrorKind::Integrity);

    // Unknown source
    let err = compile_rule_pack_from_inputs_with_links(
        "2026.12.13",
        &inputs,
        Some(("rune-links.toml", "format_version = 1\n[[link]]\nfrom = \"elder.fehu\"\nto = \"yf-lb.fe\"\nkind = \"same\"\nsources = [\"no-such-source\"]\n")),
    )
    .unwrap_err();
    assert_eq!(err.kind, AuthoringErrorKind::Integrity);

    // Duplicate link
    let dup = "format_version = 1\n[[link]]\nfrom = \"elder.fehu\"\nto = \"yf-lb.fe\"\nkind = \"same\"\nsources = [\"unicode-runic\"]\n[[link]]\nfrom = \"elder.fehu\"\nto = \"yf-lb.fe\"\nkind = \"same\"\nsources = [\"unicode-runic\"]\n";
    let err = compile_rule_pack_from_inputs_with_links(
        "2026.12.13",
        &inputs,
        Some(("rune-links.toml", dup)),
    )
    .unwrap_err();
    assert_eq!(err.kind, AuthoringErrorKind::Integrity);
}
