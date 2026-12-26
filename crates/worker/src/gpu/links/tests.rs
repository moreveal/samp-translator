use super::*;

#[test]
fn only_bounded_clean_fields_reach_the_tokenizer() {
    let marked = "Дом \x1fпродан";
    assert_eq!(source(marked, "ru", "en").as_deref(), Some("Дом продан"));
    for (from, to) in [("ru", "ru"), ("RU", "en"), ("ru", "eng"), ("", "en")] {
        assert!(source(marked, from, to).is_none());
    }
    for s in [
        "one",
        "a\x1f",
        "\x1fb",
        "a\x1f\x1fb",
        "a\x1f\tb",
        "a\x1f\x1eb",
    ] {
        assert!(source(s, "en", "ru").is_none());
    }
    assert!(source(&["a"; 32].join("\x1f"), "en", "ru").is_some());
    assert!(source(&["a"; 33].join("\x1f"), "en", "ru").is_none());
    assert!(source(&format!("a\x1f{}", "я".repeat(2048)), "ru", "en").is_none());
    assert!(items(&"a ".repeat(MAX_ITEMS + 1)).is_none());
    assert!(items(&"я".repeat(193)).is_none());
    assert!(pack(&vec!["x".into(); MAX_TOKENS + 1]).is_none());
    for token in ["", "a\0b", "a\x1fb"] {
        assert!(pack(&[token.into()]).is_none());
    }
}

#[test]
fn offsets_preserve_exact_utf8_bytes_and_spacing() {
    let pieces = ["▁не", "▁한", "글"].map(String::from);
    assert_eq!(offsets(&pieces, "не 한글").unwrap(), [0..4, 4..8, 8..11]);
    for changed in ["не  한글", "не 한", "не 한글!", "не 漢글"] {
        assert!(offsets(&pieces, changed).is_none());
    }
    let phrase = Phrase::new("Don't say ‘can’t’.", "en").unwrap();
    assert_eq!(phrase.unit(0), "Don't");
    assert_eq!(phrase.unit(3), "can’t");
    let ids = owners("Don\x1f't say ‘can’t’.", &phrase);
    assert_eq!(ids[0], UNLINKED);
    assert_eq!(ids[3], 1);
}

#[test]
fn repeated_punctuation_follows_links_across_reordering() {
    let src = Phrase::new("Итого: Сегодня:", "ru").unwrap();
    let dst = Phrase::new("Today:  Total:", "en").unwrap();
    let ids = owners("Итого: \x1fСегодня:", &src);
    // Higher cross-category scores must not move words onto colons.
    let reverse = vec![
        vec![0., 9., 3., 9.],
        vec![9., 1., 9., 4.],
        vec![4., 9., 0., 9.],
        vec![9., 3., 9., 1.],
    ];
    let links = assign(&src, &dst, &ids, reverse, || {
        panic!("unexpected second pass")
    })
    .unwrap();
    assert_eq!(runs(&ids, &dst, &links), "1:Today:  \x1f0:Total:");
}

#[test]
fn merged_words_share_one_field_or_require_a_clear_winner() {
    let src = Phrase::new("не согласен", "ru").unwrap();
    let dst = Phrase::new("disagree", "en").unwrap();
    let reverse = vec![vec![2., 2.]];
    let shared = assign(&src, &dst, &[0, 0], reverse.clone(), || {
        panic!("same field")
    })
    .unwrap();
    assert_eq!(runs(&[0, 0], &dst, &shared), "0:disagree");
    let split = [0, 1];
    let tied = assign(&src, &dst, &split, reverse.clone(), || {
        Some(vec![vec![1.], vec![1.]])
    })
    .unwrap();
    assert_eq!(runs(&split, &dst, &tied), "32:disagree");
    assert!(assign(&src, &dst, &split, reverse, || None).is_none());
    for scores in [[MIN_GAIN, 0.], [1., f32::NAN], [1., f32::INFINITY]] {
        assert_eq!(winner(scores.into_iter(), 0.), None);
    }
}

#[test]
fn discontinuous_highlight_needs_bidirectional_support() {
    let src = Phrase::new("Выключи его", "ru").unwrap();
    let dst = Phrase::new("Turn it off", "en").unwrap();
    let ids = owners("Выключи\x1f его", &src);
    for (extra, expected) in [
        (2., "0:Turn \x1f1:it \x1f0:off"),
        (0., "0:Turn \x1f1:it \x1f32:off"),
    ] {
        let reverse = vec![vec![3., 0.], vec![0., 3.], vec![2., 0.]];
        let forward = vec![vec![3., 0., extra], vec![0., 3., 1.]];
        let links = assign(&src, &dst, &ids, reverse, || Some(forward)).unwrap();
        assert_eq!(runs(&ids, &dst, &links), expected);
    }
}
