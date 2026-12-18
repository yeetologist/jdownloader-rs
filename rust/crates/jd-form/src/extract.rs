use regex::Regex;

const SPACE: &str = r"[\t\n\x0B\f\r ]";
const NAME: &str = "[fF][oO][rR][mM]";

#[derive(Debug, Clone)]
pub struct Extractor {
    comments: Regex,
    forms: Regex,
}

impl Extractor {
    pub fn new() -> Result<Self, regex::Error> {
        let open = format!("<{SPACE}*{NAME}(?:>|{SPACE}+[^>]*>)");
        let pattern = format!(
            "(?s)<{SPACE}*{NAME}{SPACE}+[^>]*/{SPACE}*>|{open}.*?<{SPACE}*/{SPACE}*{NAME}{SPACE}*>|{open}.+"
        );
        Ok(Self {
            comments: Regex::new("(?s)<!--.*?-->")?,
            forms: Regex::new(&pattern)?,
        })
    }

    #[must_use]
    pub fn forms(&self, html: &str) -> Vec<String> {
        let cleaned = self.comments.replace_all(html, "");
        self.forms
            .find_iter(&cleaned)
            .map(|found| found.as_str().to_owned())
            .collect()
    }
}
