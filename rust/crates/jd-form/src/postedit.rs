#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Variables {
    entries: Vec<(Option<String>, Option<String>)>,
}

fn simple_upper(c: char) -> char {
    let mut upper = c.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(single), None) => single,
        _ => c,
    }
}

fn simple_lower(c: char) -> char {
    if c == '\u{130}' {
        return 'i';
    }
    let mut lower = c.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(single), None) => single,
        _ => c,
    }
}

fn equals_ignore_case(left: &str, right: &str) -> bool {
    left.encode_utf16().count() == right.encode_utf16().count()
        && left.chars().count() == right.chars().count()
        && left.chars().zip(right.chars()).all(|(a, b)| {
            if a == b {
                return true;
            }
            let (upper_a, upper_b) = (simple_upper(a), simple_upper(b));
            upper_a == upper_b || simple_lower(upper_a) == simple_lower(upper_b)
        })
}

impl Variables {
    pub fn add(&mut self, key: Option<&str>, value: Option<&str>) {
        self.entries
            .push((key.map(str::to_owned), value.map(str::to_owned)));
    }

    pub fn put(&mut self, key: Option<&str>, value: Option<&str>) {
        let entry = (key.map(str::to_owned), value.map(str::to_owned));
        match self.position(key) {
            Some(index) => self.entries[index] = entry,
            None => self.entries.push(entry),
        }
    }

    #[must_use]
    pub fn lookup(&self, key: Option<&str>) -> Option<(Option<&str>, Option<&str>)> {
        self.position(key).map(|index| {
            let (key, value) = &self.entries[index];
            (key.as_deref(), value.as_deref())
        })
    }

    #[must_use]
    pub fn entries(&self) -> &[(Option<String>, Option<String>)] {
        &self.entries
    }

    fn position(&self, key: Option<&str>) -> Option<usize> {
        let key = key?;
        self.entries.iter().position(|(existing, _)| {
            existing
                .as_deref()
                .is_some_and(|existing| equals_ignore_case(existing, key))
        })
    }
}
