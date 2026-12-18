#![forbid(unsafe_code)]

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Full,
    Simple,
}

impl Encoding {
    #[must_use]
    pub fn encode(self, text: &str) -> String {
        let mut output = String::with_capacity(text.len());
        let mut chars = text.chars();
        let mut after_cr = false;
        while let Some(mut ch) = chars.next() {
            if ch == '\u{ffff}' {
                break;
            }
            if self == Self::Simple && after_cr && ch == '\n' {
                ch = chars.next().unwrap_or('\u{ffff}');
            }
            after_cr = ch == '\r';
            match ch {
                '<' => output.push_str("&lt;"),
                '>' => output.push_str("&gt;"),
                '&' => output.push_str("&amp;"),
                '"' => output.push_str("&quot;"),
                '\r' | '\n' => output.push_str("<br>"),
                _ if self == Self::Full && (ch == '\t' || ch.is_ascii_punctuation()) => {
                    let code = ch as u8;
                    output.push_str("&#");
                    for digit in [code / 100, code / 10 % 10, code % 10] {
                        output.push(char::from(b'0' + digit));
                    }
                    output.push(';');
                }
                _ => output.push(ch),
            }
        }
        output
    }
}

#[cfg(test)]
mod tests {
    use super::Encoding::{Full, Simple};

    #[test]
    fn markup_and_existing_entities_are_escaped_again() {
        for style in [Full, Simple] {
            assert_eq!(style.encode("<x>\"&amp"), "&lt;x&gt;&quot;&amp;amp");
        }
        assert_eq!(Full.encode("&lt;"), "&amp;lt&#059;");
        assert_eq!(Simple.encode("&lt;"), "&amp;lt;");
    }

    #[test]
    fn decimal_entities_are_padded_and_ascii_only() {
        let text = "\t!'_~A9。—";
        assert_eq!(Full.encode(text), "&#009;&#033;&#039;&#095;&#126;A9。—");
        assert_eq!(Simple.encode(text), text);
    }

    #[test]
    fn simple_reads_past_a_paired_line_feed() {
        assert_eq!(Full.encode("\r\n"), "<br><br>");
        assert_eq!(Simple.encode("\r\n"), "<br>\u{ffff}");
        assert_eq!(Simple.encode("\r\n\r\n<"), "<br><br>&lt;");
        assert_eq!(Simple.encode("\r\n\n"), "<br><br>");
    }

    #[test]
    fn iterator_sentinel_only_stops_at_loop_entry() {
        for style in [Full, Simple] {
            assert_eq!(style.encode("🦀\0\u{ffff}&"), "🦀\0");
        }
        assert_eq!(Simple.encode("\r\n\u{ffff}&"), "<br>\u{ffff}&amp;");
        assert_eq!(Simple.encode("\r\n\u{10ffff}"), "<br>\u{10ffff}");
    }
}
