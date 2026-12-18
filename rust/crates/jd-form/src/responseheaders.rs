use crate::case::equals_ignore_case;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResponseHeaders {
    entries: Vec<(Option<String>, Vec<String>)>,
}

fn trim(text: &str) -> &str {
    text.trim_matches(|c| c <= ' ')
}

fn same_key(left: &str, right: &str) -> bool {
    equals_ignore_case(left, right) && left.to_lowercase() == right.to_lowercase()
}

fn split(line: &str) -> (Option<&str>, &str) {
    match line.find(": ") {
        Some(index) if index > 0 => (Some(&line[..index]), &line[index + 2..]),
        _ => match line.find(':') {
            Some(index) if index > 0 => (Some(&line[..index]), &line[index + 1..]),
            _ => (None, line),
        },
    }
}

fn end(block: &str) -> usize {
    let bytes = [block.as_bytes(), b"\r\n\r\n"].concat();
    for position in 2..=bytes.len() {
        let last = |back: usize| bytes[position - back];
        if last(2) == b'\n' && last(1) == b'\n' {
            return (position - 2).min(block.len());
        }
        if position >= 4 && last(3) == b'\n' && last(2) == b'\r' && last(1) == b'\n' {
            return (position - 3).min(block.len());
        }
    }
    block.len()
}

impl ResponseHeaders {
    #[must_use]
    pub fn parse(block: &str) -> Self {
        let mut lines: Vec<&str> = block[..end(block)]
            .split('\n')
            .map(|line| line.strip_suffix('\r').unwrap_or(line))
            .collect();
        while lines.last().is_some_and(|line| line.is_empty()) {
            lines.pop();
        }
        let mut headers = Self::default();
        for line in lines {
            let (key, value) = split(line);
            let key = key.map(trim);
            let value = trim(value).to_owned();
            let slot =
                headers
                    .entries
                    .iter_mut()
                    .find(|(existing, _)| match (existing.as_deref(), key) {
                        (None, None) => true,
                        (Some(a), Some(b)) => same_key(a, b),
                        _ => false,
                    });
            match slot {
                Some((_, values)) => values.push(value),
                None => headers.entries.push((key.map(str::to_owned), vec![value])),
            }
        }
        headers
    }

    #[must_use]
    pub fn get(&self, key: &str) -> Option<&str> {
        self.all(key).first().map(String::as_str)
    }

    #[must_use]
    pub fn all(&self, key: &str) -> &[String] {
        self.entries
            .iter()
            .find(|(existing, _)| existing.as_deref().is_some_and(|name| same_key(name, key)))
            .map_or(&[], |(_, values)| values.as_slice())
    }

    #[must_use]
    pub fn entries(&self) -> &[(Option<String>, Vec<String>)] {
        &self.entries
    }
}
