use crate::Error;
use jd_download::{
    collection::{ProviderKind, is_media_handoff_url},
    direct::Inbox,
    linkmeta::{self, Availability, Media, MediaItem, Meta, MetaStore},
};
use jd_form::cancel::CancelToken;
use jd_media::{
    metadata::{MediaInfo, inspect_media, sanitize_component},
    playlist::{MixedUrlPolicy, PlaylistRequest, inspect_playlist},
    routing::{RouteMode, classify_url, is_mixed_video_and_playlist, is_playlist_url},
    tools::{ToolSuite, discover_suite},
};
use serde::Serialize;
use std::{collections::BTreeSet, ffi::OsString, io, path::Path};
use url::Url;

type Result<T = ()> = std::result::Result<T, Error>;

const MEDIA_LIMIT: usize = 256;
pub(crate) const TOOLS_MISSING: &str =
    "yt-dlp is not available. Set it up in Settings > Media tools, then retry this item.";

#[derive(Debug, Default, Serialize)]
pub(crate) struct Batch {
    pub added: usize,
    pub refreshed: usize,
    pub duplicates: usize,
    pub filtered: usize,
    pub replaced: usize,
    pub folders: Vec<Folder>,
    pub media_added: usize,
    pub media_failed: usize,
    pub media_offline_skipped: usize,
    pub failures: Vec<Failure>,
}

#[derive(Debug, Serialize)]
pub(crate) struct Folder {
    pub source: String,
    pub files: usize,
    pub failed_subfolders: usize,
}

#[derive(Debug, Serialize)]
pub(crate) struct Failure {
    pub source: String,
    pub reason: String,
}

impl Batch {
    pub fn fail(&mut self, source: &Url, reason: &dyn std::fmt::Display) {
        self.failures.push(Failure {
            source: linkmeta::safe_source(source).unwrap_or_else(|| display(source)),
            reason: reason.to_string(),
        });
    }

    pub fn emit(&self) -> Result {
        println!(
            "{}",
            serde_json::to_string(self).map_err(|e| io::Error::other(e.to_string()))?
        );
        Ok(())
    }
}

fn display(url: &Url) -> String {
    format!(
        "{}://{}{}",
        url.scheme(),
        url.host_str().unwrap_or_default(),
        url.path()
    )
}

fn native(url: &Url) -> bool {
    !matches!(
        ProviderKind::detect(url),
        ProviderKind::Direct | ProviderKind::Media
    )
}

#[must_use]
pub(crate) fn is_media(url: &Url) -> bool {
    !native(url)
        && jd_media::process::validate_public_url(url.as_str()).is_ok()
        && (is_media_handoff_url(url) || classify_url(url, RouteMode::Auto).uses_media_engine())
}

#[must_use]
pub(crate) fn media_candidates(text: &str) -> Vec<Url> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for token in text.split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>')) {
        let token = token.trim_end_matches(['.', ',', ')', ']']);
        if token.len() > 4096 || !token.contains("://") {
            continue;
        }
        let Ok(mut url) = Url::parse(token) else {
            continue;
        };
        url.set_fragment(None);
        if is_media(&url) && seen.insert(url.as_str().to_owned()) {
            out.push(url);
            if out.len() >= MEDIA_LIMIT {
                break;
            }
        }
    }
    out
}

fn ytdlp(suite: &ToolSuite) -> Option<&Path> {
    suite
        .ytdlp
        .path
        .as_deref()
        .filter(|_| suite.ytdlp.available)
}

fn defaults() -> Media {
    Media {
        quality: "best".into(),
        audio: "original".into(),
        ..Media::default()
    }
}

fn item_name(title: &str, ext: Option<&str>) -> Option<String> {
    let stem = sanitize_component(title);
    (!stem.is_empty()).then(|| format!("{stem}.{}", ext.unwrap_or("mp4")))
}

fn from_info(info: &MediaInfo, mixed: bool) -> Meta {
    let mut meta = Meta::listed("media", item_name(&info.title, info.ext.as_deref()), None);
    meta.provider_id = Some(format!("{}:{}", info.extractor, info.media_id));
    meta.availability = Availability::Online;
    meta.checked_ms = Some(meta.discovered_ms);
    meta.variant = Some("best".into());
    let max_height = info.formats.iter().filter_map(|f| f.height).max();
    meta.media = Some(Media {
        extractor: info.extractor.clone(),
        media_id: info.media_id.clone(),
        title: info.title.clone(),
        uploader: info.uploader.clone().or_else(|| info.channel.clone()),
        duration_secs: info.duration_secs,
        max_height,
        mixed_playlist: mixed,
        estimated_bytes: info
            .formats
            .iter()
            .filter_map(jd_media::metadata::MediaFormat::estimated_bytes)
            .max(),
        ..defaults()
    });
    meta
}

fn failed(url: &Url, reason: &str) -> Meta {
    let mut meta = Meta::listed("media", None, None);
    meta.availability = Availability::Error;
    meta.reason = Some(reason.to_owned());
    meta.source = linkmeta::safe_source(url);
    meta.media = Some(Media {
        title: display(url),
        ..defaults()
    });
    meta
}

fn key(meta: &Meta, url: &Url) -> String {
    meta.media
        .as_ref()
        .filter(|m| !m.media_id.is_empty())
        .map_or_else(
            || format!("pending:{url}"),
            |m| format!("{}:{}", m.extractor, m.media_id).to_ascii_lowercase(),
        )
}

async fn resolve(ytdlp: &Path, url: &Url, token: &CancelToken) -> Vec<(Url, Meta)> {
    let mixed = is_mixed_video_and_playlist(url);
    if is_playlist_url(url) && !mixed {
        let req = PlaylistRequest {
            mixed_policy: MixedUrlPolicy::FullPlaylist,
            ..PlaylistRequest::default()
        };
        return match inspect_playlist(ytdlp, url.as_str(), &req, token).await {
            Ok(list) => list
                .entries
                .into_iter()
                .filter_map(|entry| {
                    let entry_url = Url::parse(&entry.public_url).ok()?;
                    let mut meta = Meta::listed("media", item_name(&entry.title, None), None);
                    meta.provider_id = Some(format!("{}:{}", entry.extractor, entry.media_id));
                    meta.package = Some(list.title.clone());
                    meta.variant = Some("best".into());
                    meta.media = Some(Media {
                        extractor: entry.extractor,
                        media_id: entry.media_id,
                        title: entry.title,
                        uploader: entry.uploader,
                        duration_secs: entry.duration_secs,
                        playlist: Some(list.title.clone()),
                        playlist_index: Some(entry.index),
                        ..defaults()
                    });
                    Some((entry_url, meta))
                })
                .collect(),
            Err(error) => vec![(url.clone(), failed(url, &error.to_string()))],
        };
    }
    match inspect_media(ytdlp, url.as_str(), token).await {
        Ok(info) => {
            let public = Url::parse(&info.public_url).unwrap_or_else(|_| url.clone());
            vec![(public, from_info(&info, mixed))]
        }
        Err(error) => vec![(url.clone(), failed(url, &error.to_string()))],
    }
}

pub(crate) async fn stage_media(root: &Path, urls: &[Url], batch: &mut Batch) -> Result {
    if urls.is_empty() {
        return Ok(());
    }
    let token = CancelToken::default();
    let suite = discover_suite(&crate::media::load_tool_overrides(root), &token).await;
    let store = MetaStore::open(&root.join(linkmeta::FILE)).await?;
    let existing = store.media().await?;
    for url in urls {
        let resolved = match ytdlp(&suite) {
            Some(path) => resolve(path, url, &token).await,
            None => vec![(url.clone(), failed(url, TOOLS_MISSING))],
        };
        let stale: Vec<u64> = existing
            .iter()
            .filter(|item| {
                item.url == url.as_str() && item.meta.availability == Availability::Error
            })
            .map(|item| item.id)
            .collect();
        store.remove_media(&stale).await?;
        for (item_url, meta) in resolved {
            let error = meta.availability == Availability::Error;
            if error {
                batch.media_failed += 1;
                batch.fail(
                    url,
                    &meta.reason.as_deref().unwrap_or("media inspection failed"),
                );
            }
            match store
                .add_media(&key(&meta, &item_url), item_url.as_str(), &meta)
                .await?
            {
                Some(_) if !error => batch.media_added += 1,
                Some(_) => (),
                None => batch.duplicates += 1,
            }
        }
    }
    Ok(())
}

#[derive(Serialize)]
struct Row {
    id: u64,
    url: String,
    folder: Option<String>,
    meta: Option<Meta>,
    route: Route,
}

#[derive(Serialize)]
struct Route {
    #[serde(flatten)]
    route: jd_download::providers::Route,
    explain: String,
}

impl Route {
    fn of(url: &Url) -> Self {
        let route = jd_download::providers::classify(url);
        Self {
            explain: route.explain(),
            route,
        }
    }
}

#[derive(Serialize)]
struct Listing {
    version: u32,
    links: Vec<Row>,
    media: Vec<MediaItem>,
}

pub(crate) async fn links_json(root: &Path) -> Result {
    let inbox = Inbox::open(&root.join("links.db")).await?;
    let urls = inbox.list().await?;
    let folders = inbox.folders().await?;
    let store = MetaStore::existing(root).await?;
    let mut metas = match &store {
        Some(store) => store.all().await?,
        None => std::collections::HashMap::new(),
    };
    let media = match &store {
        Some(store) => store.media().await?,
        None => Vec::new(),
    };
    let links = (1u64..)
        .zip(urls)
        .zip(folders)
        .map(|((id, url), folder)| Row {
            id,
            route: Route::of(&url),
            meta: metas.remove(url.as_str()),
            url: url.into(),
            folder: folder.and_then(|f| f.to_str().map(str::to_owned)),
        })
        .collect();
    let listing = Listing {
        version: linkmeta::VERSION,
        links,
        media,
    };
    println!(
        "{}",
        serde_json::to_string(&listing).map_err(|e| io::Error::other(e.to_string()))?
    );
    Ok(())
}

fn select(spec: &str, items: &[MediaItem]) -> Result<Vec<u64>> {
    if spec == "all" {
        return Ok(items.iter().map(|i| i.id).collect());
    }
    let mut ids = BTreeSet::new();
    for part in spec.split(',') {
        let (start, end) = part.split_once('-').unwrap_or((part, part));
        let start: u64 = start.trim().parse().map_err(|_| Error::Usage)?;
        let end: u64 = end.trim().parse().map_err(|_| Error::Usage)?;
        if start == 0 || end < start || end - start > 100_000 {
            return Err(Error::Usage);
        }
        ids.extend(start..=end);
    }
    Ok(items
        .iter()
        .map(|i| i.id)
        .filter(|id| ids.contains(id))
        .collect())
}

fn text(args: &mut std::slice::Iter<'_, OsString>) -> Result<String> {
    args.next()
        .and_then(|s| s.to_str())
        .map(str::to_owned)
        .ok_or(Error::Usage)
}

pub(crate) async fn media_items(root: &Path, args: &[OsString]) -> Result {
    let mut args = args.iter();
    let verb = text(&mut args)?;
    let store = MetaStore::open(&root.join(linkmeta::FILE)).await?;
    let items = store.media().await?;
    match verb.as_str() {
        "remove" => {
            let ids = select(&text(&mut args)?, &items)?;
            println!("Removed {} media items", store.remove_media(&ids).await?);
            Ok(())
        }
        "set" => set_variant(&store, &items, &mut args).await,
        "queue" => {
            let ids = select(&text(&mut args)?, &items)?;
            let package = match (args.next(), args.next()) {
                (None, None) => None,
                (Some(flag), Some(name)) if flag == "--package" => {
                    Some(name.to_str().ok_or(Error::Usage)?.to_owned())
                }
                _ => return Err(Error::Usage),
            };
            queue(root, &store, &items, &ids, package).await
        }
        "retry" | "playlist" => {
            let ids = select(&text(&mut args)?, &items)?;
            let urls: Vec<Url> = items
                .iter()
                .filter(|i| ids.contains(&i.id))
                .filter_map(|i| Url::parse(&expansion(i, verb == "playlist")).ok())
                .collect();
            let mut batch = Batch::default();
            stage_media(root, &urls, &mut batch).await?;
            batch.emit()
        }
        _ => Err(Error::Usage),
    }
}

fn expansion(item: &MediaItem, playlist: bool) -> String {
    if !playlist {
        return item.meta.source.clone().unwrap_or_else(|| item.url.clone());
    }
    Url::parse(&item.url).map_or_else(
        |_| item.url.clone(),
        |url| {
            let list: Vec<(String, String)> = url
                .query_pairs()
                .filter(|(k, _)| k == "list")
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect();
            let mut out = url;
            out.set_query(None);
            out.set_path("/playlist");
            out.query_pairs_mut().extend_pairs(list);
            out.into()
        },
    )
}

async fn set_variant(
    store: &MetaStore,
    items: &[MediaItem],
    args: &mut std::slice::Iter<'_, OsString>,
) -> Result {
    let id: u64 = text(args)?.parse().map_err(|_| Error::Usage)?;
    let item = items.iter().find(|i| i.id == id).ok_or(Error::Usage)?;
    let mut meta = item.meta.clone();
    let media = meta.media.get_or_insert_with(defaults);
    while let Some(flag) = args.next() {
        let value = text(args)?;
        match flag.to_str() {
            Some("--quality") if jd_media::select::QualityPreset::parse_label(&value).is_some() => {
                media.quality = value;
            }
            Some("--audio") if jd_media::select::AudioFormat::parse_label(&value).is_some() => {
                media.audio = value;
            }
            Some("--subtitles") if value.len() <= 64 => media.subtitles = value,
            _ => return Err(Error::Usage),
        }
    }
    meta.variant = Some(variant_label(media));
    store.update_media(id, &meta).await?;
    println!("{id} {}", meta.variant.as_deref().unwrap_or_default());
    Ok(())
}

#[must_use]
pub(crate) fn variant_label(media: &Media) -> String {
    let mut label = media.quality.clone();
    if media.audio != "original" && !media.audio.is_empty() {
        label = format!("{label} + {}", media.audio);
    }
    if !media.subtitles.is_empty() {
        label = format!("{label} + subs {}", media.subtitles);
    }
    label
}

async fn queue(
    root: &Path,
    store: &MetaStore,
    items: &[MediaItem],
    ids: &[u64],
    package: Option<String>,
) -> Result {
    let mut first = None;
    let token = CancelToken::default();
    let suite = discover_suite(&crate::media::load_tool_overrides(root), &token).await;
    for item in items.iter().filter(|i| ids.contains(&i.id)) {
        let media = item.meta.media.clone().unwrap_or_else(defaults);
        if item.meta.availability == Availability::Error {
            eprintln!(
                "media item {}: {}",
                item.id,
                item.meta.reason.as_deref().unwrap_or(TOOLS_MISSING)
            );
            first.get_or_insert(Error::Media(TOOLS_MISSING.to_owned()));
            continue;
        }
        let args = crate::media::AddMediaArgs {
            url: item.url.clone(),
            output_dir: std::env::current_dir()?,
            quality: jd_media::select::QualityPreset::parse_label(&media.quality)
                .unwrap_or_default(),
            audio: jd_media::select::AudioFormat::parse_label(&media.audio).unwrap_or_default(),
            subtitles: crate::media::subtitles(&media.subtitles),
            playlist: false,
            range: None,
            confirm_large: false,
            template: None,
            collision: jd_media::transfer::CollisionPolicy::Fail,
            package: package.clone().or_else(|| item.meta.package.clone()),
            json: false,
        };
        match crate::media::run_add_media(root, &suite, args, &token).await {
            Ok(()) => {
                store.remove_media(&[item.id]).await?;
            }
            Err(error) => {
                eprintln!("media item {}: {error}", item.id);
                first.get_or_insert(error);
            }
        }
    }
    first.map_or(Ok(()), Err)
}
