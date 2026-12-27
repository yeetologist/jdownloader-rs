mod domains;

pub use domains::ALL_DOMAINS;

use crate::{
    crawl::{Entry, Error, Options, Output, dedupe_entries},
    hosts, providers, templates,
};
use jd_form::cancel::CancelToken;
use reqwest::Url;
use std::collections::{HashSet, VecDeque};

pub const DEFAULT_MAX_DEPTH: usize = 4;
const HARD_MAX_DEPTH: usize = 8;

fn allowed_authority(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none()
        && url.host_str().is_some()
}

fn allowed_native_container(url: &Url) -> bool {
    allowed_authority(url) && !providers::is_passive_media(url)
}

macro_rules! dispatch_decrypters {
    ($($m:ident),+ $(,)?) => {
        #[cfg(test)]
        #[must_use]
        pub(crate) const fn pack_domain_slices() -> &'static [&'static [&'static str]] {
            &[$(crate::$m::ALL_DOMAINS),+]
        }

        #[must_use]
        pub fn is_any_container(url: &Url) -> bool {
            if !allowed_authority(url) {
                return false;
            }
            $(if crate::$m::is_container(url) { return true; })+
            false
        }

        #[must_use]
        pub fn is_container(url: &Url) -> bool {
            if !allowed_native_container(url) {
                return false;
            }
            $(if crate::$m::is_container(url) { return true; })+
            false
        }

        #[must_use]
        pub fn canonical(url: &Url) -> Option<Url> {
            if !allowed_authority(url) {
                return None;
            }
            $(if crate::$m::is_container(url) { return crate::$m::canonical(url); })+
            None
        }

        #[must_use]
        pub fn link_id(url: &Url) -> Option<String> {
            if !allowed_authority(url) {
                return None;
            }
            $(if crate::$m::is_container(url) { return crate::$m::link_id(url); })+
            None
        }

        #[must_use]
        pub fn site_host(url: &Url) -> Option<&'static str> {
            if !allowed_authority(url) {
                return None;
            }
            $(if crate::$m::is_container(url) { return crate::$m::site_host(url); })+
            None
        }

        pub fn crawl(url: &Url, options: &Options, cancel: &CancelToken) -> Result<Output, Error> {
            if cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            if !allowed_authority(url) {
                return Err(Error::InvalidUrl);
            }
            $(
                if crate::$m::is_container(url) {
                    return crate::$m::crawl(url, options, cancel);
                }
            )+
            Err(Error::InvalidUrl)
        }
    };
}

dispatch_decrypters!(
    dec_engines,
    dec_cloud_folders,
    dec_hoster_folders,
    dec_galleries_top,
    dec_archive_social,
    dec_booru_manga,
    dec_shorteners,
    dec_protectors,
    dec_audio_video,
    dec_porn_embed,
    dec_social_docs,
    dec_manga_comics_more,
    dec_video_profiles,
    dec_folders_cloud_more,
    dec_streaming_media,
    dec_folders_more_a,
    dec_folders_more_b,
    dec_galleries_more,
    dec_mediathek_dach,
    dec_pack_01,
    dec_pack_02,
    dec_pack_03,
    dec_pack_04,
    dec_pack_05,
    dec_pack_06,
    dec_pack_07,
    dec_pack_08,
    dec_pack_09,
    dec_pack_10,
    dec_pack_11,
    dec_pack_12,
    dec_pack_13,
    dec_pack_14,
    dec_pack_15,
    dec_pack_16,
    dec_pack_17,
);

fn visit_key(url: &Url) -> String {
    canonical(url)
        .unwrap_or_else(|| url.clone())
        .as_str()
        .to_owned()
}

fn should_recurse(url: &Url) -> bool {
    is_container(url) && !hosts::is_file(url) && !templates::is_file(url)
}

fn inherit_metadata(mut entry: Entry, package: Option<&str>, subdir: Option<&str>) -> Entry {
    if entry.package.is_none()
        && let Some(pkg) = package
    {
        entry.package = Some(pkg.to_owned());
    }
    if entry.subdir.is_none()
        && let Some(dir) = subdir
    {
        entry.subdir = Some(dir.to_owned());
    }
    entry
}

pub fn crawl_recursive(
    url: &Url,
    options: &Options,
    max_depth: usize,
    cancel: &CancelToken,
) -> Result<Output, Error> {
    crawl_recursive_with(url, options, max_depth, cancel, crawl)
}

fn crawl_recursive_with<F>(
    url: &Url,
    options: &Options,
    max_depth: usize,
    cancel: &CancelToken,
    mut step: F,
) -> Result<Output, Error>
where
    F: FnMut(&Url, &Options, &CancelToken) -> Result<Output, Error>,
{
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    let limit = max_depth.min(HARD_MAX_DEPTH);
    let root = step(url, options, cancel)?;
    let root_package = root.package.clone();
    let mut partial = root.partial;
    let mut visited = HashSet::new();
    visited.insert(visit_key(url));
    let mut queue: VecDeque<(Entry, usize)> = root.items.into_iter().map(|e| (e, 0)).collect();
    let mut out = Vec::new();
    while let Some((entry, depth)) = queue.pop_front() {
        if cancel.is_cancelled() {
            partial.get_or_insert(Error::Cancelled);
            break;
        }
        if out.len() >= options.max_items {
            break;
        }
        if depth < limit && should_recurse(&entry.url) {
            let key = visit_key(&entry.url);
            if !visited.insert(key) {
                continue;
            }
            match step(&entry.url, options, cancel) {
                Ok(child) => {
                    if partial.is_none() {
                        partial = child.partial;
                    }
                    let pkg = child
                        .package
                        .as_deref()
                        .or(entry.package.as_deref())
                        .or(root_package.as_deref());
                    let dir = entry.subdir.as_deref();
                    for nested in child.items {
                        queue.push_back((inherit_metadata(nested, pkg, dir), depth + 1));
                    }
                }
                Err(err) => {
                    partial.get_or_insert(err);
                    out.push(entry);
                }
            }
        } else {
            out.push(entry);
        }
    }
    let mut items = dedupe_entries(out);
    if items.len() > options.max_items {
        items.truncate(options.max_items);
    }
    Ok(Output {
        package: root_package,
        items,
        partial,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{collection::ProviderKind, providers};
    use std::collections::BTreeSet;

    #[test]
    fn all_decrypter_domains_are_clean_and_routed() {
        let mut seen = BTreeSet::new();
        for &d in ALL_DOMAINS {
            assert_eq!(d, d.to_ascii_lowercase(), "{d}");
            assert!(seen.insert(d), "duplicate decrypter domain {d}");
            assert_eq!(
                providers::host_provider(d),
                Some(ProviderKind::Decrypters),
                "{d}"
            );
        }
        for slice in pack_domain_slices() {
            for &d in *slice {
                assert!(
                    providers::host_provider(d).is_some() || providers::is_media_site(d),
                    "unrouted decrypter domain {d}"
                );
            }
        }
    }

    #[test]
    fn rejects_credentials_non_http_and_lookalikes() {
        for raw in [
            "ftp://bit.ly/abc123",
            "https://user:pass@bit.ly/abc123",
            "https://bit.ly.evil.test/abc123",
            "https://filecrypt.cc.evil.test/Container/0123456789.html",
        ] {
            let Ok(u) = Url::parse(raw) else { continue };
            assert!(!is_container(&u), "{raw}");
            assert!(crawl(&u, &Options::default(), &CancelToken::default()).is_err());
        }
    }

    #[test]
    fn recursive_crawl_follows_chained_containers_and_breaks_cycles() {
        let Ok(start) = Url::parse("https://tinyurl.com/hop1") else {
            return;
        };
        let Ok(hop2) = Url::parse("https://ouo.io/hop2") else {
            return;
        };
        let Ok(alias_root) = Url::parse("https://preview.tinyurl.com/hop1") else {
            return;
        };
        let Ok(leaf) = Url::parse("https://1fichier.com/?final01") else {
            return;
        };
        let Ok(failing) = Url::parse("https://tinyurl.com/fail3") else {
            return;
        };
        assert!(is_container(&start));
        assert_eq!(site_host(&start), Some("tinyurl.com"));
        assert_eq!(link_id(&start), link_id(&alias_root));

        let mut calls = 0usize;
        let out = crawl_recursive_with(
            &start,
            &Options::default(),
            DEFAULT_MAX_DEPTH,
            &CancelToken::default(),
            |u, _, _| {
                calls += 1;
                if u.path() == "/hop1" {
                    let mut child = Entry::new(hop2.clone());
                    child.subdir = Some("sub".into());
                    Ok(Output {
                        package: Some("RootPkg".into()),
                        items: vec![child, Entry::new(failing.clone())],
                        partial: None,
                    })
                } else if u.path() == "/hop2" {
                    Ok(Output {
                        package: None,
                        items: vec![Entry::new(alias_root.clone()), Entry::new(leaf.clone())],
                        partial: None,
                    })
                } else {
                    Err(Error::PasswordRequired)
                }
            },
        );
        let Ok(out) = out else {
            return;
        };
        assert_eq!(calls, 3);
        assert_eq!(out.package.as_deref(), Some("RootPkg"));
        assert_eq!(out.partial, Some(Error::PasswordRequired));
        assert_eq!(out.items.len(), 2);
        assert_eq!(out.items[0].url, failing);
        assert_eq!(out.items[1].url, leaf);
        assert_eq!(out.items[1].package.as_deref(), Some("RootPkg"));
        assert_eq!(out.items[1].subdir.as_deref(), Some("sub"));

        let bounded = crawl_recursive_with(
            &start,
            &Options::default(),
            0,
            &CancelToken::default(),
            |_, _, _| {
                Ok(Output {
                    package: None,
                    items: vec![Entry::new(hop2.clone())],
                    partial: None,
                })
            },
        );
        if let Ok(bounded) = bounded {
            assert_eq!(bounded.items.len(), 1);
            assert_eq!(bounded.items[0].url, hop2);
        }

        let cancel = CancelToken::default();
        cancel.cancel();
        assert_eq!(
            crawl_recursive(&start, &Options::default(), DEFAULT_MAX_DEPTH, &cancel),
            Err(Error::Cancelled)
        );
    }
}
