use super::{Collected, Error, Result};
use crate::{diagnostics, grabber::Batch};
use jd_download::{
    collection::ProviderKind as Kind,
    googledrive::{self, FileStatus},
    hosts, k2s, kvs,
    linkmeta::{Availability, Meta},
    mediafire,
    providers::{self, Restriction},
    rapidgator, streamcash, templates, turbobit, xfs,
};
use jd_form::cancel::CancelToken;
use url::Url;

type Listing = (Meta, Option<Error>);

pub(crate) fn supported(url: &Url) -> bool {
    use Kind::{
        GoogleDrive, Hosts, Katfile, Keep2Share, Kvs, KvsDemo, Lulustream, Mediafire, My3cloud,
        Rapidgator, Streamcash, Templates, Turbobit, Uploadrar, Xfs,
    };
    let route = providers::classify(url);
    route.kind == providers::LinkKind::File
        && matches!(
            route.provider,
            Uploadrar
                | Katfile
                | Lulustream
                | My3cloud
                | KvsDemo
                | Streamcash
                | GoogleDrive
                | Mediafire
                | Keep2Share
                | Turbobit
                | Rapidgator
                | Xfs
                | Kvs
                | Templates
                | Hosts
        )
}

fn cloud(url: &Url, cancel: &CancelToken) -> Result<Listing> {
    if googledrive::is_file(url) {
        let info = googledrive::check(url, cancel)?;
        let mut meta = Meta::listed("google_drive", info.name, info.size)
            .with_checksum("md5", info.md5.as_deref())
            .with_checksum("sha256", info.sha256.as_deref());
        if info.mime.is_some() {
            meta.mime = info.mime;
        }
        let restriction = match info.status {
            FileStatus::Online => None,
            FileStatus::Quota(s) => Some(googledrive::Error::Quota(s)),
            FileStatus::Infected => Some(googledrive::Error::Infected),
            FileStatus::Restricted => Some(googledrive::Error::Restricted),
        };
        return Ok((meta, restriction.map(Error::from)));
    }
    let info = mediafire::check(url, cancel)?;
    let restriction = if info.deleted {
        Some(mediafire::Error::Missing)
    } else if info.private {
        Some(mediafire::Error::Private)
    } else if info.password_protected {
        Some(mediafire::Error::Password)
    } else {
        None
    };
    let meta = Meta::listed("mediafire", info.name, info.size)
        .with_checksum("md5", info.md5.as_deref())
        .with_checksum("sha256", info.sha256.as_deref());
    Ok((meta, restriction.map(Error::from)))
}

fn api(url: &Url, cancel: &CancelToken) -> Result<Listing> {
    if k2s::is_file(url) {
        let info = k2s::check(url, cancel)?;
        let mut meta = Meta::listed("keep2share", Some(info.name), info.size)
            .with_checksum("md5", info.md5.as_deref());
        meta.mime = info.mime.or(meta.mime);
        let restriction = match info.access {
            _ if !info.available => Some(k2s::Error::Missing),
            k2s::Access::Premium => Some(k2s::Error::Premium),
            k2s::Access::Private => Some(k2s::Error::Private),
            k2s::Access::Public => None,
        };
        return Ok((meta, restriction.map(Error::from)));
    }
    let info = turbobit::check(url, cancel)?;
    let mut meta = Meta::listed("turbobit", Some(info.name), info.size);
    meta.estimated = meta.size.is_some() && !info.exact_size;
    let restriction = if !info.available {
        Some(turbobit::Error::Missing)
    } else if info.premium_only {
        Some(turbobit::Error::Premium)
    } else {
        None
    };
    Ok((meta, restriction.map(Error::from)))
}

fn inspect(url: &Url, cancel: &CancelToken) -> Result<Listing> {
    let provider = Kind::detect(url);
    let label = provider.label();
    match provider {
        Kind::GoogleDrive | Kind::Mediafire => cloud(url, cancel),
        Kind::Keep2Share | Kind::Turbobit => api(url, cancel),
        Kind::Rapidgator => {
            let info = rapidgator::check(url, cancel)?;
            let mut meta =
                Meta::listed(label, info.name, info.size).with_checksum("md5", info.md5.as_deref());
            meta.estimated = meta.size.is_some() && !info.size_exact;
            Ok((meta, info.restriction.map(Error::from)))
        }
        Kind::KvsDemo | Kind::Kvs => {
            let info = kvs::check(url, cancel)?;
            let mut meta = Meta::listed(label, info.name, info.size);
            meta.variant = info.variant;
            let issue = info.restriction.or_else(|| {
                info.variants
                    .first()
                    .is_none_or(|v| v.hls)
                    .then_some(kvs::Error::Unsupported)
            });
            Ok((meta, issue.map(Error::from)))
        }
        Kind::Streamcash => {
            let info = streamcash::check(url, cancel)?;
            let mut meta = Meta::listed(label, Some(info.name), info.size);
            meta.variant = info.variant;
            Ok((meta, info.restriction.map(Error::from)))
        }
        Kind::Uploadrar | Kind::Katfile | Kind::Lulustream | Kind::My3cloud | Kind::Xfs => {
            let info = xfs::check(url, cancel)?;
            let variant = info.variant();
            let size = info.size.or_else(|| info.variant_size());
            let mut meta = Meta::listed(label, info.name, size);
            meta.estimated = meta.size.is_some() && !info.exact;
            if matches!(provider, Kind::Lulustream | Kind::My3cloud) {
                meta.variant = variant;
            }
            let issue = info.restriction.or_else(|| {
                (provider == Kind::Lulustream && info.variants.is_empty())
                    .then_some(xfs::Error::Unsupported)
            });
            Ok((meta, issue.map(Error::from)))
        }
        Kind::Templates => {
            let info = templates::check(url, cancel)?;
            let meta = Meta::listed(label, Some(info.name), info.size);
            let issue = (!info.available).then_some(templates::Error::Missing);
            Ok((meta, issue.map(Error::from)))
        }
        Kind::Hosts => {
            let info = hosts::check(url, cancel)?;
            let meta = Meta::listed(label, info.name, info.size);
            let issue = info
                .restriction
                .or_else(|| (!info.available).then_some(hosts::Error::Missing));
            Ok((meta, issue.map(Error::from)))
        }
        _ => Err(xfs::Error::Unsupported.into()),
    }
}

pub(super) fn enrich(item: &mut Collected, batch: &mut Batch) -> Option<Error> {
    let url = &item.url;
    if item.meta.is_some() || !(supported(url) || providers::unsupported_page(url)) {
        return None;
    }
    let route = providers::classify(url);
    let (mut meta, issue) = inspect(url, &CancelToken::default()).unwrap_or_else(|err| {
        let provider = url
            .host_str()
            .and_then(providers::host_provider)
            .unwrap_or(route.provider);
        let name = rapidgator::url_filename(url);
        (Meta::listed(provider.label(), name, None), Some(err))
    });
    meta = meta.with_source(url).online();
    meta.provider_id = route.id;
    if let Some(err) = &issue {
        batch.fail(url, err);
        meta.restriction = diagnostics::restriction(err).or(Some(Restriction::Unavailable));
        meta.availability = if meta.restriction == Some(Restriction::Removed) {
            Availability::Offline
        } else {
            Availability::Error
        };
        meta.reason = Some(err.to_string());
    } else if meta.estimated {
        meta.reason = Some("estimated size".into());
    }
    item.meta = Some(meta);
    issue
}

pub(super) async fn check(root: &std::path::Path, url: &Url, id: u64) -> Result {
    let mut item = Collected::from(url.clone());
    let issue = enrich(&mut item, &mut Batch::default());
    let mut meta = item.meta.ok_or(Error::Url)?;
    if let Some(store) = jd_download::linkmeta::MetaStore::existing(root).await?
        && let Some(previous) = store.all().await?.remove(url.as_str())
    {
        meta.package = previous.package;
        meta.folder = previous.folder;
        meta.source = previous.source.or(meta.source);
    }
    let mut info = jd_download::metadata::Metadata::listed(&meta);
    let estimated = meta.estimated;
    let filename = meta.name.clone();
    let expected_size = meta.size;
    super::remember_listing(root, &[(url.to_string(), meta)]).await?;
    if let Some(error) = issue {
        let _ = crate::attention::record_link(root, id, url, filename, expected_size, &error);
        if diagnostics::restriction(&error) != Some(Restriction::Removed) {
            return Err(error);
        }
    } else {
        let _ = crate::attention::resolve_link(root, id);
    }
    let display = info.to_string();
    if estimated {
        info.length = None;
    }
    let extra = crate::collection::file_pass(root, url, &info).await?;
    let suffix = if estimated { " estimated=true" } else { "" };
    println!("{id} {display}{suffix}");
    for line in extra {
        println!("{id} {line}");
    }
    Ok(())
}

pub(super) fn file_rules(
    rules: &crate::collection::Rules,
    url: &Url,
    meta: &Meta,
    filtered: &mut Vec<crate::collection::Filtered>,
) -> Result {
    use crate::collection::{Verdict, known_link};
    let facts = jd_download::collection::facts::Facts {
        filename: meta.name.clone(),
        size: meta.size.filter(|_| !meta.estimated),
        available: true,
        sha256: None,
        checked_at: meta.discovered_ms / 1000,
    };
    let link = known_link(url, Some(&facts), None)?;
    if let Verdict::Filtered(entry) = rules.filter_file(&link)
        && !filtered.iter().any(|e| e.url == entry.url)
    {
        filtered.push(entry);
    }
    Ok(())
}

pub(super) async fn listed_variant(root: &std::path::Path, url: &Url) -> Result<Option<String>> {
    if !matches!(
        Kind::detect(url),
        Kind::Lulustream | Kind::KvsDemo | Kind::Streamcash
    ) {
        return Ok(None);
    }
    let Some(store) = jd_download::linkmeta::MetaStore::existing(root).await? else {
        return Ok(None);
    };
    Ok(store
        .variant(url.as_str())
        .await?
        .filter(|name| name != "original"))
}

pub(super) fn pin(dir: &std::path::Path, quality: &str) -> Result {
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    std::io::Write::write_all(&mut temp, quality.as_bytes())?;
    temp.persist(dir.join("native-variant"))
        .map_err(|e| e.error)?;
    Ok(())
}

pub(crate) fn verify_variant(dir: &std::path::Path, current: Option<&str>) -> Result {
    let path = dir.join("native-variant");
    match path.symlink_metadata() {
        Ok(meta) if meta.is_file() && meta.len() <= 4096 => {
            if Some(std::fs::read_to_string(path)?.as_str()) == current {
                Ok(())
            } else {
                Err(xfs::Error::Unsupported.into())
            }
        }
        Ok(_) => Err(Error::Path),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err.into()),
    }
}

pub(super) fn cap(
    job: &super::Job,
    policies: Option<&jd_download::insights::profiles::ProfileStore>,
    limit: usize,
    per_host: usize,
) -> Option<usize> {
    let url = Url::parse(&job.url).ok()?;
    let spec = providers::classify(&url).spec()?;
    if supported(&url)
        && let Some(active) = policies.filter(|p| p.active_profile().is_some())
    {
        return Some(
            active
                .resolve_for_url(&job.url, limit, per_host, 1)
                .effective_per_host,
        );
    }
    spec.max_simultaneous
}

pub(super) fn plan(url: &Url) -> Result<jd_download::plugin::Plan> {
    if supported(url) {
        return Ok(jd_download::plugin::Plan {
            url: url.clone(),
            filename: None,
        });
    }
    Ok(crate::commands::registry()?.resolve(url, &CancelToken::default())?)
}
