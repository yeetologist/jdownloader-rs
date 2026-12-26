use crate::model::Link;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Kind {
    #[default]
    All,
    Archive,
    Video,
    Audio,
    Image,
    Document,
    Other,
}

impl Kind {
    pub(crate) const ALL: [Self; 7] = [
        Self::All,
        Self::Archive,
        Self::Video,
        Self::Audio,
        Self::Image,
        Self::Document,
        Self::Other,
    ];

    pub(crate) fn of(name: &str) -> Self {
        let ext = file(name)
            .rsplit_once('.')
            .map_or_else(String::new, |(_, ext)| ext.to_ascii_lowercase());
        match ext.as_str() {
            "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "zst" | "tgz" => Self::Archive,
            "mp4" | "mkv" | "webm" | "avi" | "mov" | "m4v" | "ts" => Self::Video,
            "mp3" | "flac" | "ogg" | "opus" | "wav" | "m4a" | "aac" => Self::Audio,
            "jpg" | "jpeg" | "png" | "gif" | "webp" | "avif" | "bmp" => Self::Image,
            "pdf" | "epub" | "txt" | "doc" | "docx" | "odt" | "md" => Self::Document,
            _ => Self::Other,
        }
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::All => "All types",
            Self::Archive => "Archives",
            Self::Video => "Video",
            Self::Audio => "Audio",
            Self::Image => "Images",
            Self::Document => "Documents",
            Self::Other => "Other",
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Availability {
    #[default]
    All,
    Available,
    Unavailable,
    Unchecked,
}

impl Availability {
    pub(crate) const ALL: [Self; 4] = [
        Self::All,
        Self::Available,
        Self::Unavailable,
        Self::Unchecked,
    ];
}

impl fmt::Display for Availability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::All => "Any status",
            Self::Available => "Available",
            Self::Unavailable => "Unavailable or failed",
            Self::Unchecked => "Unchecked",
        })
    }
}

pub(crate) const ALL_HOSTS: &str = "All hosts";

pub(crate) fn host(name: &str) -> &str {
    name.split_once('/').map_or(name, |(host, _)| host)
}

pub(crate) fn file(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or_default()
}

pub(super) struct Catalog {
    pub hosts: Vec<String>,
    pub duplicates: BTreeMap<u64, Duplicate>,
}

impl Catalog {
    pub fn new(links: &[Link]) -> Self {
        Self {
            hosts: hosts(links),
            duplicates: duplicates(links),
        }
    }
}

pub(crate) fn hosts(links: &[Link]) -> Vec<String> {
    let set: BTreeSet<&str> = links.iter().map(|l| host(&l.name)).collect();
    std::iter::once(ALL_HOSTS)
        .chain(set)
        .map(str::to_owned)
        .collect()
}

pub(crate) fn key(name: &str) -> String {
    let (host, path) = name.split_once('/').unwrap_or((name, ""));
    let host = host.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    format!("{host}/{}", path.trim_end_matches('/'))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Duplicate {
    Same(u64),
    Mirror(u64),
}

impl fmt::Display for Duplicate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Same(id) => write!(f, "Duplicate of #{id}"),
            Self::Mirror(id) => write!(f, "Same file as #{id}"),
        }
    }
}

pub(crate) fn duplicates(links: &[Link]) -> BTreeMap<u64, Duplicate> {
    let mut seen = BTreeMap::new();
    let mut files = BTreeMap::new();
    let mut found = BTreeMap::new();
    for link in links {
        if let Some(&first) = seen.get(&key(&link.name)) {
            found.insert(link.id, Duplicate::Same(first));
            continue;
        }
        seen.insert(key(&link.name), link.id);
        let name = file(&link.name);
        if !name.contains('.') {
            continue;
        }
        if let Some(&first) = files.get(name) {
            found.insert(link.id, Duplicate::Mirror(first));
        } else {
            files.insert(name.to_owned(), link.id);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_hosts_types_and_duplicates() {
        let links: Vec<Link> = [
            "1 https://www.One.test/a/file.ZIP",
            "2 https://one.test/a/file.ZIP/",
            "3 https://mirror.test/x/file.ZIP",
            "4 https://one.test/dir/",
            "5 https://two.test/dir/",
            "6 https://one.test/a/File.zip",
        ]
        .iter()
        .map(|l| Link::parse(l).unwrap())
        .collect();
        assert_eq!(Kind::of(&links[0].name), Kind::Archive);
        assert_eq!(Kind::of(&links[3].name), Kind::Other);
        assert_eq!(
            hosts(&links),
            [
                ALL_HOSTS,
                "mirror.test",
                "one.test",
                "two.test",
                "www.one.test"
            ]
        );
        let found = duplicates(&links);
        assert_eq!(found.get(&2), Some(&Duplicate::Same(1)));
        assert_eq!(found.get(&3), Some(&Duplicate::Mirror(1)));
        assert_eq!(found.get(&5), None);
        assert_eq!(found.get(&6), None);
        assert_eq!(found.len(), 2);
        assert_eq!(found[&3].to_string(), "Same file as #1");
    }
}
