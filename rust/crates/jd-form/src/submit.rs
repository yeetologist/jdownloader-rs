use crate::InputField;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissingSubmit(pub Option<String>);

impl std::fmt::Display for MissingSubmit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "No such Submitfield: {}",
            self.0.as_deref().unwrap_or("null")
        )
    }
}

impl std::error::Error for MissingSubmit {}

fn usable(fields: &[(&InputField, bool)], index: usize) -> bool {
    fields
        .get(index)
        .is_some_and(|(field, submit)| *submit && !field.disabled)
}

#[must_use]
pub fn preferred_submit(fields: &[(&InputField, bool)], preferred: Option<usize>) -> Option<usize> {
    if let Some(index) = preferred
        && fields.get(index).is_some_and(|(field, _)| !field.disabled)
    {
        return Some(index);
    }
    let mut best: Option<(usize, &InputField)> = None;
    for (index, (field, submit)) in fields.iter().enumerate() {
        if !*submit || field.disabled {
            continue;
        }
        best = match best {
            None => Some((index, field)),
            Some((_, current)) if current.key.is_none() && field.key.is_some() => {
                Some((index, field))
            }
            Some((_, current)) if current.value.is_none() && field.value.is_some() => {
                Some((index, field))
            }
            kept => kept,
        };
    }
    best.map(|(index, _)| index)
}

#[must_use]
pub fn set_preferred_submit(
    fields: &[(&InputField, bool)],
    current: Option<usize>,
    candidate: Option<usize>,
) -> Option<usize> {
    match candidate {
        None => None,
        Some(index) if usable(fields, index) => Some(index),
        Some(_) => current,
    }
}

pub fn set_preferred_submit_value(
    fields: &[(&InputField, bool)],
    query: Option<&str>,
) -> Result<Option<usize>, MissingSubmit> {
    let value = |index: usize| {
        fields
            .get(index)
            .and_then(|(field, _)| field.value.as_deref())
    };
    let submits = || fields.iter().enumerate().filter(|(_, (_, submit))| *submit);
    let chosen = submits()
        .find(|(index, _)| equals_ignore_case(value(*index), query))
        .or_else(|| submits().find(|(index, _)| contains_ignore_case(value(*index), query)));
    match chosen {
        Some((index, _)) => Ok(set_preferred_submit(fields, None, Some(index))),
        None => Err(MissingSubmit(query.map(str::to_owned))),
    }
}

fn equals_ignore_case(left: Option<&str>, right: Option<&str>) -> bool {
    match (left, right) {
        (None, None) => true,
        (Some(left), Some(right)) => crate::case::equals_ignore_case(left, right),
        _ => false,
    }
}

fn contains_ignore_case(input: Option<&str>, needle: Option<&str>) -> bool {
    let (Some(input), Some(needle)) = (input, needle) else {
        return false;
    };
    if needle.encode_utf16().count() > input.encode_utf16().count() {
        return false;
    }
    input.contains(needle) || input.to_lowercase().contains(&needle.to_lowercase())
}
