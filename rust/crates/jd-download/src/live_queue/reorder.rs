use std::collections::HashSet;
use std::hash::Hash;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Target<T> {
    Up,
    Down,
    Top,
    Bottom,
    Before(T),
    After(T),
    ToIndex(usize),
}

#[must_use]
pub fn apply<T>(items: &[T], selected: &[T], target: &Target<T>) -> Vec<T>
where
    T: Clone + Eq + Hash,
{
    if items.is_empty() || selected.is_empty() {
        return items.to_vec();
    }
    let set: HashSet<&T> = selected.iter().collect();
    if !items.iter().any(|item| set.contains(item)) {
        return items.to_vec();
    }
    match target {
        Target::Up => move_up(items, &set),
        Target::Down => move_down(items, &set),
        Target::Top => move_to_index(items, &set, 0),
        Target::Bottom => move_to_index(items, &set, items.len()),
        Target::ToIndex(idx) => move_to_index(items, &set, *idx),
        Target::Before(anchor) => move_relative(items, &set, anchor, false),
        Target::After(anchor) => move_relative(items, &set, anchor, true),
    }
}

fn move_up<T: Clone + Eq + Hash>(items: &[T], set: &HashSet<&T>) -> Vec<T> {
    let mut out = items.to_vec();
    for i in 1..out.len() {
        if set.contains(&out[i]) && !set.contains(&out[i - 1]) {
            out.swap(i - 1, i);
        }
    }
    out
}

fn move_down<T: Clone + Eq + Hash>(items: &[T], set: &HashSet<&T>) -> Vec<T> {
    let mut out = items.to_vec();
    for i in (0..out.len().saturating_sub(1)).rev() {
        if set.contains(&out[i]) && !set.contains(&out[i + 1]) {
            out.swap(i, i + 1);
        }
    }
    out
}

fn move_to_index<T: Clone + Eq + Hash>(items: &[T], set: &HashSet<&T>, index: usize) -> Vec<T> {
    let mut moving = Vec::new();
    let mut staying = Vec::with_capacity(items.len());
    for item in items {
        if set.contains(item) {
            moving.push(item.clone());
        } else {
            staying.push(item.clone());
        }
    }
    let insert_at = index.min(staying.len());
    let mut out = Vec::with_capacity(items.len());
    out.extend_from_slice(&staying[..insert_at]);
    out.extend(moving);
    out.extend_from_slice(&staying[insert_at..]);
    out
}

fn move_relative<T: Clone + Eq + Hash>(
    items: &[T],
    set: &HashSet<&T>,
    anchor: &T,
    after: bool,
) -> Vec<T> {
    if set.contains(anchor) {
        return items.to_vec();
    }
    let mut moving = Vec::new();
    let mut staying = Vec::with_capacity(items.len());
    let mut anchor_pos = None;
    for item in items {
        if set.contains(item) {
            moving.push(item.clone());
        } else {
            if item == anchor {
                anchor_pos = Some(staying.len());
            }
            staying.push(item.clone());
        }
    }
    let Some(pos) = anchor_pos else {
        return items.to_vec();
    };
    let insert_at = if after { pos + 1 } else { pos };
    let mut out = Vec::with_capacity(items.len());
    out.extend_from_slice(&staying[..insert_at]);
    out.extend(moving);
    out.extend_from_slice(&staying[insert_at..]);
    out
}
