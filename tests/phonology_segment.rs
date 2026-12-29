use wurda_alphabet::{
    Alphabet, AlphabetError, Boundary, Manner, PhonologyUnitKind, Place, SegmentLength, SoundClass,
    Stage, YesNo,
};

fn sound_ids(units: &[wurda_alphabet::PhonologyUnit]) -> Vec<String> {
    units
        .iter()
        .map(|u| match &u.kind {
            PhonologyUnitKind::Sound { id, .. } => id.clone(),
            PhonologyUnitKind::Boundary(Boundary::Word) => "#".to_owned(),
            PhonologyUnitKind::Boundary(Boundary::Element) => "+".to_owned(),
        })
        .collect()
}

#[test]
fn segment_proto_germanic_features_and_spans() {
    let alpha = Alphabet::builtin();
    let input = "*wulfaz";
    let seg = alpha.segment("gem-pro.wiktionary", input, true).unwrap();

    assert_eq!(seg.normalised_text, "wulfaz");
    assert_eq!(sound_ids(&seg.units), vec!["w", "u", "l", "f", "a", "z"]);

    let f_unit = &seg.units[3];
    assert_eq!(&input[f_unit.span.start..f_unit.span.end], "f");
    match &f_unit.kind {
        PhonologyUnitKind::Sound {
            id,
            class,
            features,
        } => {
            assert_eq!(id, "f");
            assert_eq!(*class, SoundClass::Consonant);
            assert_eq!(features.place, Some(Place::Labial));
            assert_eq!(features.manner, Some(Manner::Fricative));
            assert_eq!(features.voice, Some(YesNo::No));
        }
        other => panic!("expected sound unit, got {other:?}"),
    }

    assert!(seg.trace.iter().any(|s| s.stage == Stage::Segment));

    let gastiz = alpha
        .segment("gem-pro.wiktionary", "*gastiz", false)
        .unwrap();
    assert_eq!(sound_ids(&gastiz.units)[0], "g");
    assert!(gastiz.trace.is_empty());

    let mannaz = alpha
        .segment("gem-pro.wiktionary", "*mannaz", true)
        .unwrap();
    assert_eq!(sound_ids(&mannaz.units), vec!["m", "a", "n", "a", "z"]);
    let nn = &mannaz.units[2];
    assert_eq!(&"*mannaz"[nn.span.start..nn.span.end], "nn");
    match &nn.kind {
        PhonologyUnitKind::Sound { features, .. } => {
            assert_eq!(features.length, Some(SegmentLength::Long));
        }
        other => panic!("expected sound unit, got {other:?}"),
    }
    assert!(mannaz.trace.iter().any(|s| s.rule == "gem.gemination"));

    let bankiz = alpha
        .segment("gem-pro.wiktionary", "*bankiz", true)
        .unwrap();
    assert_eq!(sound_ids(&bankiz.units), vec!["b", "a", "ŋ", "k", "i", "z"]);
    assert!(bankiz.trace.iter().any(|s| s.rule == "gem.velar-nasal"));
}

#[test]
fn segment_old_norse_preserves_original_spans() {
    let alpha = Alphabet::builtin();
    let ulfr = alpha.segment("non.wiktionary", "ulfr", false).unwrap();
    assert_eq!(sound_ids(&ulfr.units), vec!["u", "l", "f", "r"]);
    assert_eq!(
        &"ulfr"[ulfr.units[0].span.start..ulfr.units[0].span.end],
        "u"
    );
    assert_eq!(
        &"ulfr"[ulfr.units[1].span.start..ulfr.units[1].span.end],
        "l"
    );
    assert_eq!(
        &"ulfr"[ulfr.units[2].span.start..ulfr.units[2].span.end],
        "f"
    );
    assert_eq!(
        &"ulfr"[ulfr.units[3].span.start..ulfr.units[3].span.end],
        "r"
    );

    let steinn = alpha.segment("non.wiktionary", "steinn", false).unwrap();
    assert_eq!(sound_ids(&steinn.units), vec!["s", "t", "e", "i", "n"]);
    match &steinn.units[4].kind {
        PhonologyUnitKind::Sound { features, .. } => {
            assert_eq!(features.length, Some(SegmentLength::Long));
        }
        other => panic!("expected sound unit, got {other:?}"),
    }

    let dental = alpha.segment("non.wiktionary", "ðaþ", false).unwrap();
    assert_eq!(sound_ids(&dental.units), vec!["θ", "a", "θ"]);
    assert_eq!(
        &"ðaþ"[dental.units[0].span.start..dental.units[0].span.end],
        "ð"
    );
    assert_eq!(
        &"ðaþ"[dental.units[2].span.start..dental.units[2].span.end],
        "þ"
    );
}

#[test]
fn segment_gothic_old_english_and_old_frisian() {
    let alpha = Alphabet::builtin();

    let haurn = alpha.segment("got.wiktionary", "haurn", false).unwrap();
    assert_eq!(sound_ids(&haurn.units), vec!["x", "a", "u", "r", "n"]);

    let wulfs = alpha.segment("got.wiktionary", "wulfs", false).unwrap();
    assert_eq!(sound_ids(&wulfs.units), vec!["w", "u", "l", "f", "s"]);

    let thiuda = alpha.segment("got.wiktionary", "þiuda", false).unwrap();
    assert_eq!(sound_ids(&thiuda.units), vec!["θ", "i", "u", "d", "a"]);

    let cirice = alpha.segment("ang.wiktionary", "ċiriċe", false).unwrap();
    assert_eq!(
        sound_ids(&cirice.units),
        vec!["tʃ", "i", "r", "i", "tʃ", "e"]
    );

    let gear = alpha.segment("ang.wiktionary", "ġēar", false).unwrap();
    assert_eq!(sound_ids(&gear.units), vec!["j", "e", "a", "r"]);
    match &gear.units[1].kind {
        PhonologyUnitKind::Sound { features, .. } => {
            assert_eq!(features.length, Some(SegmentLength::Long));
        }
        other => panic!("expected sound unit, got {other:?}"),
    }

    let wulf = alpha.segment("ang.wiktionary", "wulf", false).unwrap();
    assert_eq!(sound_ids(&wulf.units), vec!["w", "u", "l", "f"]);

    let skelda = alpha.segment("ofs.wiktionary", "skelda", false).unwrap();
    assert_eq!(sound_ids(&skelda.units), vec!["s", "k", "e", "l", "d", "a"]);

    let thu = alpha.segment("ofs.wiktionary", "thū", false).unwrap();
    assert_eq!(sound_ids(&thu.units), vec!["θ", "u"]);
    match &thu.units[1].kind {
        PhonologyUnitKind::Sound { features, .. } => {
            assert_eq!(features.length, Some(SegmentLength::Long));
        }
        other => panic!("expected sound unit, got {other:?}"),
    }
}

#[test]
fn segment_errors_and_determinism() {
    let alpha = Alphabet::builtin();

    let err = alpha.segment("does.not.exist", "ulfr", false).unwrap_err();
    assert!(matches!(err, AlphabetError::UnknownPhonology { .. }));
    assert_eq!(err.code(), "unknown_phonology");

    let err = alpha.segment("non.wiktionary", "   ", false).unwrap_err();
    assert!(matches!(err, AlphabetError::EmptyInput));

    let err = alpha.segment("non.wiktionary", "ulfr!", false).unwrap_err();
    assert!(matches!(
        err,
        AlphabetError::UnmappedInput { character: '!', .. }
    ));

    let long = "a".repeat(1025);
    let err = alpha.segment("non.wiktionary", &long, false).unwrap_err();
    assert!(matches!(err, AlphabetError::InputTooLong { .. }));

    let first = alpha.segment("non.wiktionary", "ulfr", true).unwrap();
    let second = alpha.segment("non.wiktionary", "ulfr", true).unwrap();
    assert_eq!(first, second);
}
