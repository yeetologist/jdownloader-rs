use crate::model::Link;
use iced::{
    Alignment::Center,
    Element, Fill,
    widget::{button, checkbox, column, container, row, scrollable, text},
};
use std::collections::{BTreeMap, BTreeSet};

const MAX_FILTERED: usize = 2_000;

#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DisplaySize {
    Unknown,
    Estimated(u64),
    Verified(u64),
}

#[cfg(test)]
impl DisplaySize {
    pub(crate) fn format(self) -> String {
        match self {
            Self::Unknown => "?".into(),
            Self::Estimated(b) => format!("~{}", human_bytes(b)),
            Self::Verified(b) => human_bytes(b),
        }
    }
}

#[cfg(test)]
fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KiB", "MiB", "GiB"];
    let mut value = bytes;
    let mut unit = 0usize;
    while value >= 1024 && unit + 1 < UNITS.len() {
        value /= 1024;
        unit += 1;
    }
    format!("{value} {}", UNITS[unit])
}

#[derive(Clone, Debug)]
pub(crate) struct FilteredItem {
    pub(crate) id: u64,
    pub(crate) link: Link,
    pub(crate) rule_id: String,
    pub(crate) rule_name: String,
    pub(crate) reason: String,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct FilteredState {
    next_id: u64,
    pub(crate) entries: Vec<FilteredItem>,
    pub(crate) selected: BTreeSet<u64>,
    pub(crate) bypassed_ordinary_filter: BTreeMap<u64, String>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum FilteredMsg {
    Toggle(u64, bool),
    RestoreSelected,
    RestoreAll,
    Clear,
}

impl FilteredState {
    pub(crate) fn sync(&mut self, items: &[(Link, String)]) {
        let selected = std::mem::take(&mut self.selected);
        self.entries.clear();
        self.next_id = 0;
        for (link, rule) in items {
            self.push(link.clone(), String::new(), rule.clone(), rule.clone());
        }
        self.selected = selected
            .into_iter()
            .filter(|id| self.entries.iter().any(|item| item.id == *id))
            .collect();
    }

    pub(crate) fn push(&mut self, link: Link, rule_id: String, rule_name: String, reason: String) {
        self.next_id += 1;
        self.entries.push(FilteredItem {
            id: self.next_id,
            link,
            rule_id,
            rule_name,
            reason,
        });
        if self.entries.len() > MAX_FILTERED {
            let overflow = self.entries.len() - MAX_FILTERED;
            self.entries.drain(0..overflow);
        }
    }

    pub(crate) fn handle(&mut self, msg: FilteredMsg) -> Vec<Link> {
        match msg {
            FilteredMsg::Toggle(id, checked) => {
                if checked {
                    self.selected.insert(id);
                } else {
                    self.selected.remove(&id);
                }
                Vec::new()
            }
            FilteredMsg::RestoreSelected => {
                let wanted = std::mem::take(&mut self.selected);
                self.restore_where(|item| wanted.contains(&item.id))
            }
            FilteredMsg::RestoreAll => {
                self.selected.clear();
                self.restore_where(|_| true)
            }
            FilteredMsg::Clear => {
                self.entries.clear();
                self.selected.clear();
                Vec::new()
            }
        }
    }

    fn restore_where(&mut self, mut predicate: impl FnMut(&FilteredItem) -> bool) -> Vec<Link> {
        let mut restored = Vec::new();
        let mut kept = Vec::with_capacity(self.entries.len());
        for item in self.entries.drain(..) {
            if predicate(&item) {
                self.bypassed_ordinary_filter
                    .insert(item.link.id, item.rule_id);
                restored.push(item.link);
            } else {
                kept.push(item);
            }
        }
        self.entries = kept;
        restored
    }

    pub(crate) fn view<M: Clone + 'static>(
        &self,
        map: impl Fn(FilteredMsg) -> M + Copy + 'static,
    ) -> Element<'_, M> {
        let header = row![
            text(format!(
                "Filtered entries ({} / cap {MAX_FILTERED})",
                self.entries.len()
            ))
            .size(16)
            .width(Fill),
            button("Restore selected")
                .style(button::primary)
                .on_press_maybe(
                    (!self.selected.is_empty()).then(|| map(FilteredMsg::RestoreSelected))
                ),
            button("Restore all")
                .style(button::secondary)
                .on_press_maybe((!self.entries.is_empty()).then(|| map(FilteredMsg::RestoreAll))),
            button("Clear filtered")
                .style(button::danger)
                .on_press_maybe((!self.entries.is_empty()).then(|| map(FilteredMsg::Clear))),
        ]
        .spacing(8)
        .align_y(Center);

        if self.entries.is_empty() {
            return column![
                header,
                container(text(
                    "No filtered entries. Rejected links appear here with their rule reason."
                ))
                .center(Fill)
            ]
            .spacing(8)
            .into();
        }

        let mut list = column![].spacing(6);
        for item in &self.entries {
            let id = item.id;
            let checked = self.selected.contains(&id);
            list = list.push(
                container(
                    row![
                        checkbox(checked)
                            .label(format!("#{}  {}", item.link.id, item.link.name))
                            .width(Fill)
                            .on_toggle(move |v| map(FilteredMsg::Toggle(id, v))),
                        text(format!("{} — {}", item.rule_name, item.reason)).size(13),
                    ]
                    .spacing(10)
                    .align_y(Center),
                )
                .padding(8)
                .style(container::rounded_box),
            );
        }
        column![header, scrollable(list).height(Fill)]
            .spacing(8)
            .into()
    }
}

#[cfg(test)]
pub(crate) fn group_by_package<'a>(links: &[&'a Link]) -> BTreeMap<String, Vec<&'a Link>> {
    let mut groups: BTreeMap<String, Vec<&'a Link>> = BTreeMap::new();
    for &link in links {
        let host = link
            .name
            .split_once('/')
            .map_or(link.name.as_str(), |(h, _)| h);
        let group_name = if host.is_empty() {
            "Various".to_owned()
        } else {
            host.to_owned()
        };
        groups.entry(group_name).or_default().push(link);
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn filtered_area_bounds_restores_and_clears() {
        let mut state = FilteredState::default();
        for i in 1..=(MAX_FILTERED + 5) {
            let link =
                Link::parse(&format!("{i} https://files.example.test/thumb_{i}.jpg")).unwrap();
            state.push(
                link,
                "deny-thumb".into(),
                "Thumbnails".into(),
                "Matched *thumb*".into(),
            );
        }
        assert_eq!(state.entries.len(), MAX_FILTERED);

        let first_id = state.entries[0].id;
        state.handle(FilteredMsg::Toggle(first_id, true));
        let restored = state.handle(FilteredMsg::RestoreSelected);
        assert_eq!(restored.len(), 1);
        assert_eq!(
            state
                .bypassed_ordinary_filter
                .get(&restored[0].id)
                .map(String::as_str),
            Some("deny-thumb")
        );

        let rest = state.handle(FilteredMsg::RestoreAll);
        assert_eq!(rest.len(), MAX_FILTERED - 1);
        assert_eq!(state.entries.len(), 0);
    }

    #[test]
    fn honest_size_formatting_and_10000_display_grouping() {
        assert_eq!(DisplaySize::Unknown.format(), "?");
        assert_eq!(DisplaySize::Estimated(2048).format(), "~2 KiB");
        assert_eq!(DisplaySize::Verified(2048).format(), "2 KiB");

        let links: Vec<Link> = (1..=10_000)
            .map(|i| {
                Link::parse(&format!(
                    "{i} https://host{}.example.test/file_{i}.bin",
                    i % 50
                ))
                .unwrap()
            })
            .collect();
        let refs: Vec<&Link> = links.iter().collect();
        let start = Instant::now();
        let grouped = group_by_package(&refs);
        let elapsed = start.elapsed();
        assert_eq!(grouped.len(), 50);
        assert!(elapsed.as_millis() < 500);
    }
}
