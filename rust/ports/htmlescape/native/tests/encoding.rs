use jd_html_encoding::{Context, InvalidCodePoint, escape, unescape};

#[test]
fn line_break_runs_depend_on_context() {
    let input = Some("\r\nA\n\r\r&\n\u{2028}🦊");
    assert_eq!(escape(input, Context::Title), " A &amp; \u{2028}🦊");
    assert_eq!(escape(input, Context::Attribute), "  A   &amp; \u{2028}🦊");
    assert_eq!(
        escape(input, Context::Text),
        "<br><br>A<br><br><br>&amp;<br>\u{2028}🦊"
    );
}

#[test]
fn contexts_escape_quotes_and_existing_references() {
    for context in [Context::Title, Context::Attribute, Context::Text] {
        assert_eq!(escape(None, context), "");
        assert_eq!(
            escape(Some("<\"'&copy;>"), context),
            "&lt;&quot;&#39;&amp;copy;&gt;"
        );
    }
}

fn check(input: &str, trim: bool, expected: &str) {
    assert_eq!(
        unescape(Some(input), trim),
        Ok(Some(expected.encode_utf16().collect()))
    );
}

#[test]
fn references_end_only_at_semicolon_or_input_end() {
    check(
        "&amp;lt; &amp text &&apos;&AMP;&lang;&rang;&euro",
        false,
        "&lt; &amp text &'&AMP;\u{2329}\u{232a}€",
    );
    check(
        "&notit;&;&unknown&amp; &#x;& #32;&#X1f60a",
        false,
        "&notit;&;&unknown& &#x;& #32;😊",
    );
}

#[test]
fn signed_java_integers_accept_bmp_digits_and_preserve_overflow() {
    check(
        "&#-1;&#0;&#x-10;&#x+41;&#６６;&#xＦａ;&#٦٧;&#𝟚;",
        false,
        "ABúC&#𝟚;",
    );
    check(
        "&#2147483648;&#-2147483648;&#-2147483649;",
        false,
        "&#2147483648;&#-2147483649;",
    );
    assert_eq!(
        unescape(Some("&#x110000;"), false),
        Err(InvalidCodePoint(0x11_0000))
    );
    assert_eq!(
        InvalidCodePoint(i32::MAX).to_string(),
        "Not a valid Unicode code point: 0x7FFFFFFF"
    );
}

#[test]
fn numeric_references_preserve_unpaired_code_units() {
    assert_eq!(
        unescape(Some("&#xD800;A&#xDFFF;&#x10FFFF;"), false),
        Ok(Some(vec![0xd800, 65, 0xdfff, 0xdbff, 0xdfff]))
    );
}

#[test]
fn trim_only_java_controls_after_decoding() {
    assert_eq!(unescape(None, true), Ok(None));
    check("", false, "");
    check("\0\t\r\n ", true, "");
    check(" &#9;&nbsp; A \u{2003}&#32;", true, "\u{a0} A \u{2003}");
    check(" &#9;A&#32;", false, " \tA ");
}
