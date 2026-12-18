use crate::{inbox::sift, model::Link};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Component, Path, PathBuf},
};

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct LinkPackageMeta {
    pub folder: String,
    pub priority: i32,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct PersistedLinkPackages {
    pub assignments: BTreeMap<u64, String>,
    pub order: Vec<String>,
    pub meta: BTreeMap<String, LinkPackageMeta>,
    #[serde(skip)]
    pub defaults: BTreeMap<u64, String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LinkDestinationPreviewRow {
    pub link_id: u64,
    pub package: String,
    pub file_name: String,
    pub target_path: PathBuf,
    pub conflict: Option<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LinkDestinationPreview {
    pub folder: PathBuf,
    pub rows: Vec<LinkDestinationPreviewRow>,
    pub conflicts: usize,
}

impl PersistedLinkPackages {
    #[must_use]
    pub fn package_of<'a>(&'a self, link: &'a Link) -> &'a str {
        self.assignments
            .get(&link.id)
            .or_else(|| self.defaults.get(&link.id))
            .map_or_else(|| sift::host(&link.name), String::as_str)
    }

    #[must_use]
    pub fn group<'a>(&'a self, links: &[&'a Link]) -> Vec<(String, Vec<&'a Link>)> {
        let mut by_pkg: BTreeMap<String, Vec<&'a Link>> = BTreeMap::new();
        for &link in links {
            let pkg = self.package_of(link).to_owned();
            by_pkg.entry(pkg).or_default().push(link);
        }
        let mut ordered = Vec::with_capacity(by_pkg.len());
        for name in &self.order {
            if let Some(items) = by_pkg.remove(name) {
                ordered.push((name.clone(), items));
            }
        }
        for (name, items) in by_pkg {
            ordered.push((name, items));
        }
        ordered
    }

    pub fn rename(
        &mut self,
        links: &[Link],
        old_name: &str,
        new_name: &str,
    ) -> Result<(), &'static str> {
        validate_name(new_name)?;
        if old_name == new_name {
            return Ok(());
        }
        let mut touched = false;
        for link in links {
            if self.package_of(link) == old_name {
                self.assignments.insert(link.id, new_name.to_owned());
                touched = true;
            }
        }
        if !touched {
            return Err("Package has no links to rename.");
        }
        if let Some(meta) = self.meta.remove(old_name) {
            self.meta.insert(new_name.to_owned(), meta);
        }
        for entry in &mut self.order {
            if entry == old_name {
                new_name.clone_into(entry);
            }
        }
        dedup_order(&mut self.order);
        Ok(())
    }

    pub fn merge(
        &mut self,
        links: &[Link],
        sources: &[String],
        target: &str,
    ) -> Result<usize, &'static str> {
        validate_name(target)?;
        let src_set: BTreeSet<&str> = sources.iter().map(String::as_str).collect();
        let mut moved = 0usize;
        for link in links {
            let current = self.package_of(link);
            if src_set.contains(current) && current != target {
                self.assignments.insert(link.id, target.to_owned());
                moved += 1;
            }
        }
        for source in sources {
            if source != target {
                self.meta.remove(source);
                self.order.retain(|name| name != source);
            }
        }
        ensure_in_order(&mut self.order, target);
        Ok(moved)
    }

    pub fn assign(&mut self, link_ids: &[u64], target: &str) -> Result<(), &'static str> {
        validate_name(target)?;
        if link_ids.is_empty() {
            return Err("Select at least one link.");
        }
        for &id in link_ids {
            self.assignments.insert(id, target.to_owned());
        }
        ensure_in_order(&mut self.order, target);
        Ok(())
    }

    pub fn split(
        &mut self,
        source: &str,
        link_ids: &[u64],
        new_name: &str,
    ) -> Result<(), &'static str> {
        validate_name(new_name)?;
        if link_ids.is_empty() {
            return Err("Select at least one link to split.");
        }
        if let Some(src_meta) = self.meta.get(source).cloned() {
            self.meta.entry(new_name.to_owned()).or_insert(src_meta);
        }
        for &id in link_ids {
            self.assignments.insert(id, new_name.to_owned());
        }
        ensure_in_order(&mut self.order, new_name);
        Ok(())
    }

    pub fn split_by_host(&mut self, links: &[Link], source: &str) -> usize {
        let mut hosts: BTreeMap<String, Vec<u64>> = BTreeMap::new();
        for link in links {
            if self.package_of(link) == source {
                hosts
                    .entry(sift::host(&link.name).to_owned())
                    .or_default()
                    .push(link.id);
            }
        }
        if hosts.len() <= 1 {
            return 0;
        }
        let src_meta = self.meta.get(source).cloned();
        let mut created = 0usize;
        for (host, ids) in hosts {
            let name = format!("{source} - {host}");
            for id in ids {
                self.assignments.insert(id, name.clone());
            }
            if let Some(meta) = &src_meta {
                self.meta.insert(name.clone(), meta.clone());
            }
            ensure_in_order(&mut self.order, &name);
            created += 1;
        }
        created
    }

    pub fn move_package(&mut self, links: &[Link], name: &str, delta: isize) {
        let refs: Vec<&Link> = links.iter().collect();
        let mut current: Vec<String> = self.group(&refs).into_iter().map(|(n, _)| n).collect();
        let Some(pos) = current.iter().position(|n| n == name) else {
            return;
        };
        let target = if delta == isize::MIN {
            0
        } else if delta == isize::MAX {
            current.len().saturating_sub(1)
        } else {
            pos.saturating_add_signed(delta)
                .min(current.len().saturating_sub(1))
        };
        if target != pos {
            let item = current.remove(pos);
            current.insert(target, item);
        }
        self.order = current;
    }

    pub fn move_before(&mut self, links: &[Link], dragged: &str, target: &str) {
        if dragged == target {
            return;
        }
        let refs: Vec<&Link> = links.iter().collect();
        let mut current: Vec<String> = self.group(&refs).into_iter().map(|(n, _)| n).collect();
        let Some(from) = current.iter().position(|n| n == dragged) else {
            return;
        };
        let item = current.remove(from);
        let to = current
            .iter()
            .position(|n| n == target)
            .unwrap_or(current.len());
        current.insert(to, item);
        self.order = current;
    }

    pub fn set_priority(&mut self, packages: &[String], priority: i32) {
        let clamped = priority.clamp(-3, 3);
        for pkg in packages {
            self.meta.entry(pkg.clone()).or_default().priority = clamped;
        }
    }

    #[must_use]
    pub fn priority_of(&self, package: &str) -> i32 {
        self.meta.get(package).map_or(0, |m| m.priority)
    }

    #[must_use]
    pub fn folder_of(&self, package: &str) -> &str {
        self.meta.get(package).map_or("", |m| m.folder.as_str())
    }

    pub fn preview_destination(
        &self,
        links: &[Link],
        packages: &[String],
        folder: &str,
    ) -> Result<LinkDestinationPreview, &'static str> {
        let path = validate_folder(folder)?;
        let selected: BTreeSet<&str> = packages.iter().map(String::as_str).collect();
        let mut seen = BTreeSet::new();
        let mut rows = Vec::new();
        let mut conflicts = 0usize;
        for link in links {
            let pkg = self.package_of(link);
            if !selected.contains(pkg) {
                continue;
            }
            let file_name = sift::file(&link.name);
            let leaf = if file_name.is_empty() {
                format!("link-{}.bin", link.id)
            } else {
                file_name.to_owned()
            };
            let target_path = path.join(&leaf);
            let conflict = if seen.insert(target_path.clone()) {
                None
            } else {
                conflicts += 1;
                Some("Duplicate output filename in selected packages".to_owned())
            };
            rows.push(LinkDestinationPreviewRow {
                link_id: link.id,
                package: pkg.to_owned(),
                file_name: leaf,
                target_path,
                conflict,
            });
        }
        Ok(LinkDestinationPreview {
            folder: path,
            rows,
            conflicts,
        })
    }

    pub fn apply_destination(
        &mut self,
        packages: &[String],
        folder: &str,
    ) -> Result<(), &'static str> {
        let _ = validate_folder(folder)?;
        for pkg in packages {
            folder.clone_into(&mut self.meta.entry(pkg.clone()).or_default().folder);
        }
        Ok(())
    }

    pub fn prune(&mut self, links: &[Link]) {
        if self.assignments.is_empty() {
            return;
        }
        let valid: BTreeSet<u64> = links.iter().map(|l| l.id).collect();
        self.assignments.retain(|id, _| valid.contains(id));
    }
}

pub fn validate_name(name: &str) -> Result<(), &'static str> {
    if matches!(name, "" | "." | "..")
        || name.trim() != name
        || name.contains(['/', '\\'])
        || name.chars().any(char::is_control)
    {
        return Err("Use a package name without slashes, control chars or outer spaces.");
    }
    Ok(())
}

fn validate_folder(folder: &str) -> Result<PathBuf, &'static str> {
    let path = Path::new(folder);
    if folder.is_empty()
        || !path.is_absolute()
        || folder.chars().any(char::is_control)
        || path.components().any(|c| c == Component::ParentDir)
    {
        return Err("Enter an absolute destination folder without '..' segments.");
    }
    Ok(path.to_path_buf())
}

fn ensure_in_order(order: &mut Vec<String>, name: &str) {
    if !order.iter().any(|item| item == name) {
        order.push(name.to_owned());
    }
}

fn dedup_order(order: &mut Vec<String>) {
    let mut seen = BTreeSet::new();
    order.retain(|item| seen.insert(item.clone()));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_links() -> Vec<Link> {
        vec![
            Link {
                id: 1,
                name: "one.test/dir/a.zip".into(),
            },
            Link {
                id: 2,
                name: "two.test/dir/b.zip".into(),
            },
            Link {
                id: 3,
                name: "one.test/dir/a.zip".into(),
            },
        ]
    }

    #[test]
    fn rename_merge_split_reorder_and_destination_preview_work() {
        let links = sample_links();
        let mut pkgs = PersistedLinkPackages::default();
        pkgs.rename(&links, "one.test", "ArchiveSet").unwrap();
        let refs: Vec<&Link> = links.iter().collect();
        let grouped = pkgs.group(&refs);
        assert_eq!(grouped[0].0, "ArchiveSet");
        assert_eq!(grouped[0].1.len(), 2);

        pkgs.set_priority(&["ArchiveSet".into()], 2);
        assert_eq!(pkgs.priority_of("ArchiveSet"), 2);

        let moved = pkgs
            .merge(&links, &["two.test".into()], "ArchiveSet")
            .unwrap();
        assert_eq!(moved, 1);

        let split_count = pkgs.split_by_host(&links, "ArchiveSet");
        assert_eq!(split_count, 2);

        pkgs.move_package(&links, "ArchiveSet - two.test", isize::MIN);
        let grouped = pkgs.group(&refs);
        assert_eq!(grouped[0].0, "ArchiveSet - two.test");

        let preview = pkgs
            .preview_destination(&links, &["ArchiveSet - one.test".into()], "/tmp/bulk-out")
            .unwrap();
        assert_eq!(preview.rows.len(), 2);
        assert_eq!(preview.conflicts, 1);
    }
}
