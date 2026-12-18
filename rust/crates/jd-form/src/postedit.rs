use crate::case::equals_ignore_case;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Variables {
    entries: Vec<(Option<String>, Option<String>)>,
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
