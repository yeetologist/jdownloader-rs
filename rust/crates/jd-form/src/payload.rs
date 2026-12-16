use crate::ParsedField;
use crate::submit::preferred_submit;

#[must_use]
pub fn included_indices(fields: &[ParsedField], preferred: Option<usize>) -> Vec<usize> {
    let controls: Vec<_> = fields
        .iter()
        .map(|field| (&field.field, field.is_submit_type()))
        .collect();
    let chosen = preferred_submit(&controls, preferred);
    controls
        .iter()
        .enumerate()
        .filter(|(index, (field, submit))| {
            let rejected = *submit && chosen.is_some_and(|kept| kept != *index);
            !rejected && !field.disabled && field.key.is_some()
        })
        .map(|(index, _)| index)
        .collect()
}
