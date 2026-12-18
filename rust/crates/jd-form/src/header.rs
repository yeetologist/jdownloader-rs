use regex::Regex;

pub struct HeaderParser {
    header: Regex,
    quoted: Regex,
    unquoted: Regex,
}

const NAME: &str = r#"([^\t\n\x0C />"'=\x00-\x1F\x7F]+)[\t\n\x0B\x0C\r ]*=[\t\n\x0B\x0C\r ]*"#;

impl HeaderParser {
    pub fn new() -> Result<Self, regex::Error> {
        Ok(Self {
            header: Regex::new(r"(?is)<[\t\n\x0B\x0C\r ]*form(.*?)>")?,
            quoted: Regex::new(&format!(r#"(?s){NAME}(?:'(.*?)'|"(.*?)")"#))?,
            unquoted: Regex::new(&format!(
                r"(?s){NAME}(.*?)(?:( )|(?:\r\n|[\n\r\x{{85}}\x{{2028}}\x{{2029}}])?\z)"
            ))?,
        })
    }

    #[must_use]
    pub fn entries(&self, html: &str) -> Vec<(String, String)> {
        let mut entries = Vec::new();
        let Some(mut header) = self
            .header
            .captures(html)
            .and_then(|caps| caps.get(1))
            .map(|found| found.as_str().to_owned())
        else {
            return entries;
        };
        loop {
            let matches = self.quoted_matches(&header);
            let matches = if matches.is_empty() {
                self.unquoted_matches(&header)
            } else {
                matches
            };
            if matches.is_empty() {
                return entries;
            }
            for (whole, key, value) in matches {
                header = header.replacen(&whole, " ", 1);
                entries.push((key, value));
            }
        }
    }

    fn quoted_matches(&self, header: &str) -> Vec<(String, String, String)> {
        self.quoted
            .captures_iter(header)
            .filter_map(|caps| {
                let value = caps.get(2).or_else(|| caps.get(3))?;
                Some((
                    caps.get(0)?.as_str().to_owned(),
                    caps.get(1)?.as_str().to_owned(),
                    value.as_str().to_owned(),
                ))
            })
            .collect()
    }

    fn unquoted_matches(&self, header: &str) -> Vec<(String, String, String)> {
        self.unquoted
            .captures_iter(header)
            .filter_map(|caps| {
                let key = caps.get(1)?;
                let value = caps.get(2)?;
                let end = caps.get(3).map_or_else(|| value.end(), |space| space.end());
                Some((
                    header.get(key.start()..end)?.to_owned(),
                    key.as_str().to_owned(),
                    value.as_str().to_owned(),
                ))
            })
            .collect()
    }
}
