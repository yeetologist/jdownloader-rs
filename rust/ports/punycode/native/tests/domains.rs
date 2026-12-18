use jd_punycode::to_ascii;

#[test]
fn separators_keep_the_initial_dot_but_drop_empty_labels() {
    assert_eq!(to_ascii(""), Ok(String::new()));
    assert_eq!(to_ascii("｡．。"), Ok(".".into()));
    assert_eq!(to_ascii("..Example..COM."), Ok("..example.com".into()));
    assert_eq!(
        to_ascii("。例え．テスト｡"),
        Ok("..xn--r8jz45g.xn--zckzah".into())
    );
}

#[test]
fn nfc_precedes_lowercasing() {
    for input in ["BÜCHER.Example", "bu\u{308}cher.example"] {
        assert_eq!(to_ascii(input), Ok("xn--bcher-kva.example".into()));
    }
    assert_eq!(to_ascii("\u{212a}\u{2e}\u{212b}"), Ok("k.xn--5ca".into()));
    assert_eq!(
        to_ascii("\u{1112}\u{1161}\u{11ab}\u{1100}\u{116e}\u{11a8}"),
        Ok("xn--3e0b707e".into())
    );
    assert_eq!(to_ascii("İSTANBUL.tr"), Ok("xn--istanbul-o0e.tr".into()));
}

#[test]
fn final_sigma_observes_word_boundaries() {
    assert_eq!(to_ascii("Α-Σ"), Ok("xn----ylb6c".into()));
    assert_eq!(to_ascii("Α-Σ-Α"), Ok("xn-----b9bc2g".into()));
    assert_eq!(to_ascii("A1Σ"), Ok("xn--a1-tbc".into()));
    assert_eq!(to_ascii("aΣ中B"), Ok("xn--ab-sbc8137e".into()));
}

#[test]
fn preserves_characters_instead_of_applying_uts46() {
    assert_eq!(to_ascii("FAẞ.DE"), Ok("xn--fa-hia.de".into()));
    assert_eq!(to_ascii("ＡＢＣ１２３"), Ok("xn--8g7ccd5pfg".into()));
    assert_eq!(to_ascii("a\u{200d}b"), Ok("xn--ab-m1t".into()));
    assert_eq!(to_ascii("A B/C"), Ok("a b/c".into()));
}

#[test]
fn processes_repeated_supplementary_scalars() {
    assert_eq!(to_ascii("😀😀a😀.💩"), Ok("xn--a-iv3sab.xn--ls8h".into()));
    assert_eq!(to_ascii("\u{10ffff}"), Ok("xn--dn32g".into()));
}

#[test]
fn sigma_connectors_require_an_adjacent_letter() {
    assert_eq!(to_ascii("A\u{ad}1Σ"), Ok("xn--a1-5da572a".into()));
    assert_eq!(to_ascii("Α-\u{300}Σ"), Ok("xn----vbb34ckc".into()));
    assert_eq!(to_ascii("aΣ-\u{300}A"), Ok("xn--a-a-hdc28g".into()));
}
