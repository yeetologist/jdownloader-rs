pub(crate) mod api_response;
pub(crate) mod api_tree;
pub mod detection;
mod family_domains;

pub use detection::{Detection, DetectionKind};

use crate::{
    collection::ProviderKind, cyberfile, decrypters, filester, gofile, googledrive, grab, hosts,
    k2s, kvs, mediafire, pixeldrain, rapidgator, streamcash, templates, turbobit, xfs,
};
use serde::{Deserialize, Serialize, Serializer, ser::SerializeStruct};
use std::fmt;
use url::Url;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkKind {
    File,
    Container,
    Media,
    Direct,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Backend {
    Native,
    Media,
    Direct,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Feature {
    Folders,
    NestedFolders,
    Md5,
    Sha256,
    Password,
    SignedRenewal,
    RetryAfter,
    CaptchaSurfaced,
    MalwareFlag,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Restriction {
    Password,
    Captcha,
    Account,
    Premium,
    RateLimited,
    Removed,
    Private,
    Unavailable,
    Unsupported,
}

impl Restriction {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Password => "password required",
            Self::Captcha => "CAPTCHA required in a browser",
            Self::Account => "account or permission required",
            Self::Premium => "premium only",
            Self::RateLimited => "rate or quota limit",
            Self::Removed => "removed or not found",
            Self::Private => "private or access denied",
            Self::Unavailable => "temporarily unavailable",
            Self::Unsupported => "unsupported link",
        }
    }
}

pub struct Spec {
    pub id: ProviderKind,
    pub name: &'static str,
    pub java: &'static [&'static str],
    pub domains: &'static [&'static str],
    pub max_chunks: usize,
    pub max_simultaneous: Option<usize>,
    pub features: &'static [Feature],
    pub file: fn(&Url) -> bool,
    pub container: fn(&Url) -> bool,
    pub link_id: fn(&Url) -> Option<String>,
    pub passive_host: fn(&str) -> bool,
    pub site_host: fn(&Url) -> Option<&'static str>,
}

impl fmt::Debug for Spec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Spec")
            .field("id", &self.id)
            .field("domains", &self.domains)
            .finish_non_exhaustive()
    }
}

pub const DIRECT_JAVA: &[&str] = &["DirectHTTP"];
pub const DIRECT_MAX_CHUNKS: usize = 20;

pub const GOFILE: Spec = Spec {
    id: ProviderKind::GoFile,
    name: "GoFile",
    java: &["GoFileIoCrawler", "GofileIo"],
    domains: &gofile::DOMAINS,
    max_chunks: 3,
    max_simultaneous: None,
    features: &[
        Feature::Folders,
        Feature::NestedFolders,
        Feature::Md5,
        Feature::Password,
        Feature::RetryAfter,
        Feature::MalwareFlag,
    ],
    file: gofile_file,
    container: gofile::is_share,
    link_id: gofile_id,
    passive_host: gofile_host,
    site_host: no_site_host,
};

pub const BUNKR: Spec = Spec {
    id: ProviderKind::Bunkr,
    name: "Bunkr",
    java: &["BunkrAlbum", "Bunkr"],
    domains: &grab::MIRRORS,
    max_chunks: 1,
    max_simultaneous: None,
    features: &[Feature::Folders, Feature::SignedRenewal],
    file: grab::is_file_page,
    container: grab::is_album,
    link_id: bunkr_id,
    passive_host: bunkr_host,
    site_host: no_site_host,
};

pub const PIXELDRAIN: Spec = Spec {
    id: ProviderKind::Pixeldrain,
    name: "Pixeldrain",
    java: &["PixeldrainComFolder", "PixeldrainCom"],
    domains: &pixeldrain::HOSTS,
    max_chunks: 1,
    max_simultaneous: Some(5),
    features: &[
        Feature::Folders,
        Feature::NestedFolders,
        Feature::Sha256,
        Feature::CaptchaSurfaced,
    ],
    file: pixeldrain::is_entry,
    container: pixeldrain::is_expandable,
    link_id: pixeldrain::link_id,
    passive_host: no_hint,
    site_host: no_site_host,
};

pub const FILESTER: Spec = Spec {
    id: ProviderKind::Filester,
    name: "Filester",
    java: &["FilesterMeFolder", "FilesterMe"],
    domains: &filester::DOMAINS,
    max_chunks: 4,
    max_simultaneous: None,
    features: &[
        Feature::Folders,
        Feature::NestedFolders,
        Feature::Sha256,
        Feature::Password,
        Feature::SignedRenewal,
    ],
    file: filester::is_file,
    container: filester::is_folder,
    link_id: filester_id,
    passive_host: no_hint,
    site_host: no_site_host,
};

pub const CYBERFILE: Spec = Spec {
    id: ProviderKind::Cyberfile,
    name: "CyberFile",
    java: &["GenericYetiShareFolder", "CyberfileSu", "YetiShareCore"],
    domains: &cyberfile::DOMAINS,
    max_chunks: cyberfile::MAX_CHUNKS,
    max_simultaneous: None,
    features: &[
        Feature::Folders,
        Feature::NestedFolders,
        Feature::Password,
        Feature::CaptchaSurfaced,
    ],
    file: cyberfile_site_file,
    container: cyberfile_site_collection,
    link_id: cyberfile::link_id,
    passive_host: cyberfile::media_host,
    site_host: no_site_host,
};

const fn xfs_spec(
    id: ProviderKind,
    site: &'static xfs::Site,
    features: &'static [Feature],
    file: fn(&Url) -> bool,
    container: fn(&Url) -> bool,
) -> Spec {
    Spec {
        id,
        name: site.name,
        java: site.java,
        domains: site.domains,
        max_chunks: site.max_chunks,
        max_simultaneous: site.max_simultaneous,
        features,
        file,
        container,
        link_id: xfs::link_id,
        passive_host: no_hint,
        site_host: no_site_host,
    }
}

const XFS_FEATURES: &[Feature] = &[
    Feature::Password,
    Feature::RetryAfter,
    Feature::CaptchaSurfaced,
    Feature::SignedRenewal,
];

pub const UPLOADRAR: Spec = xfs_spec(
    ProviderKind::Uploadrar,
    &xfs::UPLOADRAR,
    XFS_FEATURES,
    uploadrar_file,
    never,
);

pub const KATFILE: Spec = xfs_spec(
    ProviderKind::Katfile,
    &xfs::KATFILE,
    &[
        Feature::Folders,
        Feature::NestedFolders,
        Feature::Password,
        Feature::RetryAfter,
        Feature::CaptchaSurfaced,
        Feature::SignedRenewal,
    ],
    katfile_file,
    katfile_folder,
);

pub const LULUSTREAM: Spec = xfs_spec(
    ProviderKind::Lulustream,
    &xfs::LULUSTREAM,
    XFS_FEATURES,
    lulustream_file,
    never,
);

pub const KVS_DEMO: Spec = Spec {
    id: ProviderKind::KvsDemo,
    name: "KVS Demo",
    java: &["KvsDemoCom", "KernelVideoSharingComV2"],
    domains: &kvs::DOMAINS,
    max_chunks: kvs::MAX_CHUNKS,
    max_simultaneous: None,
    features: &[Feature::SignedRenewal, Feature::CaptchaSurfaced],
    file: kvs_demo_file,
    container: never,
    link_id: kvs::link_id,
    passive_host: no_hint,
    site_host: no_site_host,
};

pub const STREAMCASH: Spec = Spec {
    id: ProviderKind::Streamcash,
    name: "StreamCash",
    java: &["StreamcashTo"],
    domains: &streamcash::DOMAINS,
    max_chunks: streamcash::MAX_CHUNKS,
    max_simultaneous: None,
    features: &[Feature::RetryAfter, Feature::CaptchaSurfaced],
    file: streamcash::is_file,
    container: never,
    link_id: streamcash::link_id,
    passive_host: no_hint,
    site_host: no_site_host,
};

pub const MY3CLOUD: Spec = xfs_spec(
    ProviderKind::My3cloud,
    &xfs::MY3CLOUD,
    &[Feature::SignedRenewal, Feature::CaptchaSurfaced],
    my3cloud_file,
    never,
);

pub const GOOGLE_DRIVE: Spec = Spec {
    id: ProviderKind::GoogleDrive,
    name: "Google Drive",
    java: &["GoogleDriveCrawler", "GoogleDrive"],
    domains: &googledrive::DOMAINS,
    max_chunks: googledrive::MAX_CHUNKS,
    max_simultaneous: None,
    features: &[
        Feature::Folders,
        Feature::NestedFolders,
        Feature::Md5,
        Feature::Sha256,
        Feature::SignedRenewal,
        Feature::CaptchaSurfaced,
        Feature::MalwareFlag,
    ],
    file: googledrive::is_file,
    container: googledrive::is_folder,
    link_id: googledrive::link_id,
    passive_host: googledrive::media_host,
    site_host: no_site_host,
};

pub const MEDIAFIRE: Spec = Spec {
    id: ProviderKind::Mediafire,
    name: "MediaFire",
    java: &["MediafireComFolder", "MediafireCom"],
    domains: &mediafire::DOMAINS,
    max_chunks: mediafire::MAX_CHUNKS,
    max_simultaneous: None,
    features: &[
        Feature::Folders,
        Feature::NestedFolders,
        Feature::Md5,
        Feature::Sha256,
        Feature::Password,
        Feature::SignedRenewal,
        Feature::CaptchaSurfaced,
        Feature::MalwareFlag,
    ],
    file: mediafire::is_file,
    container: mediafire::is_folder,
    link_id: mediafire::link_id,
    passive_host: mediafire::media_host,
    site_host: no_site_host,
};

pub const KEEP2SHARE: Spec = Spec {
    id: ProviderKind::Keep2Share,
    name: "Keep2Share",
    java: &["Keep2ShareCcDecrypter", "Keep2ShareCc", "K2SApi"],
    domains: &k2s::DOMAINS,
    max_chunks: k2s::MAX_CHUNKS,
    max_simultaneous: Some(k2s::MAX_SIMULTANEOUS),
    features: &[
        Feature::Folders,
        Feature::NestedFolders,
        Feature::Md5,
        Feature::SignedRenewal,
        Feature::RetryAfter,
        Feature::CaptchaSurfaced,
    ],
    file: k2s::is_file,
    container: k2s::is_folder,
    link_id: k2s::link_id,
    passive_host: k2s::media_host,
    site_host: no_site_host,
};

pub const TURBOBIT: Spec = Spec {
    id: ProviderKind::Turbobit,
    name: "Turbobit",
    java: &["TurboBitNetFolder", "TurboBitNet", "TurbobitCore"],
    domains: &turbobit::DOMAINS,
    max_chunks: turbobit::MAX_CHUNKS,
    max_simultaneous: Some(turbobit::MAX_SIMULTANEOUS),
    features: &[
        Feature::Folders,
        Feature::NestedFolders,
        Feature::Md5,
        Feature::SignedRenewal,
        Feature::RetryAfter,
        Feature::CaptchaSurfaced,
    ],
    file: turbobit::is_file,
    container: turbobit::is_folder,
    link_id: turbobit::link_id,
    passive_host: turbobit::media_host,
    site_host: no_site_host,
};

pub const RAPIDGATOR: Spec = Spec {
    id: ProviderKind::Rapidgator,
    name: "RapidGator",
    java: &["RapidGatorNet"],
    domains: &rapidgator::DOMAINS,
    max_chunks: rapidgator::MAX_CHUNKS,
    max_simultaneous: Some(rapidgator::MAX_SIMULTANEOUS),
    features: &[
        Feature::Md5,
        Feature::Password,
        Feature::RetryAfter,
        Feature::CaptchaSurfaced,
    ],
    file: rapidgator::is_file,
    container: rapidgator::is_container,
    link_id: rapidgator::link_id,
    passive_host: rapidgator::media_host,
    site_host: no_site_host,
};

pub const XFS: Spec = Spec {
    id: ProviderKind::Xfs,
    name: "XFileSharingPro",
    java: &["XFileSharingProBasic", "GenericXFileShareProFolder"],
    domains: family_domains::XFS_DOMAINS,
    max_chunks: DIRECT_MAX_CHUNKS,
    max_simultaneous: None,
    features: &[
        Feature::Folders,
        Feature::NestedFolders,
        Feature::Password,
        Feature::RetryAfter,
        Feature::CaptchaSurfaced,
        Feature::SignedRenewal,
    ],
    file: xfs::is_extra_file,
    container: xfs::is_extra_folder,
    link_id: xfs::link_id,
    passive_host: no_hint,
    site_host: xfs::site_host,
};

pub const KVS: Spec = Spec {
    id: ProviderKind::Kvs,
    name: "KernelVideoSharing",
    java: &["KernelVideoSharingComV2"],
    domains: family_domains::KVS_DOMAINS,
    max_chunks: kvs::MAX_CHUNKS,
    max_simultaneous: None,
    features: &[Feature::SignedRenewal, Feature::CaptchaSurfaced],
    file: kvs::is_extra_file,
    container: never,
    link_id: kvs::link_id,
    passive_host: no_hint,
    site_host: kvs::site_host,
};

pub const YETISHARE: Spec = Spec {
    id: ProviderKind::YetiShare,
    name: "YetiShare",
    java: &["YetiShareCore", "GenericYetiShareFolder"],
    domains: family_domains::YETISHARE_DOMAINS,
    max_chunks: cyberfile::MAX_CHUNKS,
    max_simultaneous: None,
    features: &[
        Feature::Folders,
        Feature::NestedFolders,
        Feature::Password,
        Feature::CaptchaSurfaced,
    ],
    file: cyberfile::is_extra_file,
    container: cyberfile::is_extra_collection,
    link_id: cyberfile::link_id,
    passive_host: no_hint,
    site_host: cyberfile::site_host,
};

pub const TEMPLATES: Spec = Spec {
    id: ProviderKind::Templates,
    name: "Template Hosters",
    java: &["GenericPastebin", "XvideosCore", "Fc2Com", "GenericImgShot"],
    domains: templates::ALL_DOMAINS,
    max_chunks: templates::MAX_CHUNKS,
    max_simultaneous: None,
    features: &[
        Feature::SignedRenewal,
        Feature::RetryAfter,
        Feature::CaptchaSurfaced,
    ],
    file: templates::is_file,
    container: never,
    link_id: templates::link_id,
    passive_host: no_hint,
    site_host: templates::site_host,
};

pub const HOSTS: Spec = Spec {
    id: ProviderKind::Hosts,
    name: "Standalone Hosters",
    java: &["PluginForHost"],
    domains: hosts::ALL_DOMAINS,
    max_chunks: hosts::MAX_CHUNKS,
    max_simultaneous: None,
    features: &[
        Feature::SignedRenewal,
        Feature::RetryAfter,
        Feature::CaptchaSurfaced,
    ],
    file: hosts::is_file,
    container: never,
    link_id: hosts::link_id,
    passive_host: no_hint,
    site_host: hosts::site_host,
};

pub const DECRYPTERS: Spec = Spec {
    id: ProviderKind::Decrypters,
    name: "Decrypters",
    java: &["PluginForDecrypt"],
    domains: decrypters::ALL_DOMAINS,
    max_chunks: DIRECT_MAX_CHUNKS,
    max_simultaneous: None,
    features: &[
        Feature::Folders,
        Feature::NestedFolders,
        Feature::Password,
        Feature::CaptchaSurfaced,
    ],
    file: never,
    container: decrypters::is_container,
    link_id: decrypters::link_id,
    passive_host: no_hint,
    site_host: decrypters::site_host,
};

pub const NATIVE: [&Spec; 22] = [
    &GOFILE,
    &BUNKR,
    &PIXELDRAIN,
    &FILESTER,
    &CYBERFILE,
    &UPLOADRAR,
    &KATFILE,
    &LULUSTREAM,
    &KVS_DEMO,
    &STREAMCASH,
    &MY3CLOUD,
    &GOOGLE_DRIVE,
    &MEDIAFIRE,
    &KEEP2SHARE,
    &TURBOBIT,
    &RAPIDGATOR,
    &XFS,
    &KVS,
    &YETISHARE,
    &TEMPLATES,
    &HOSTS,
    &DECRYPTERS,
];

pub const PASSIVE_MEDIA_HOSTS: [&str; 8] = [
    "youtube.com",
    "m.youtube.com",
    "youtu.be",
    "vimeo.com",
    "twitch.tv",
    "soundcloud.com",
    "dailymotion.com",
    "media.example.test",
];

pub const MEDIA_SITES: [&str; 22] = [
    "youtube.com",
    "youtu.be",
    "vimeo.com",
    "twitch.tv",
    "dailymotion.com",
    "soundcloud.com",
    "bandcamp.com",
    "reddit.com",
    "v.redd.it",
    "tiktok.com",
    "instagram.com",
    "twitter.com",
    "x.com",
    "bilibili.com",
    "nicovideo.jp",
    "rumble.com",
    "odysee.com",
    "peertube.tv",
    "nebula.tv",
    "ted.com",
    "bbc.co.uk",
    "arte.tv",
];

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Route {
    pub provider: ProviderKind,
    pub kind: LinkKind,
    pub backend: Backend,
    pub id: Option<String>,
}

impl Serialize for Route {
    fn serialize<S: Serializer>(&self, out: S) -> Result<S::Ok, S::Error> {
        let mut route = out.serialize_struct("Route", 4)?;
        route.serialize_field("provider", self.provider.label())?;
        route.serialize_field("kind", &self.kind)?;
        route.serialize_field("backend", &self.backend)?;
        route.serialize_field("id", &self.id)?;
        route.end()
    }
}

impl Route {
    #[must_use]
    pub const fn direct() -> Self {
        Self {
            provider: ProviderKind::Direct,
            kind: LinkKind::Direct,
            backend: Backend::Direct,
            id: None,
        }
    }

    #[must_use]
    pub fn spec(&self) -> Option<&'static Spec> {
        spec(self.provider)
    }

    #[must_use]
    pub fn max_chunks(&self) -> usize {
        self.spec().map_or(DIRECT_MAX_CHUNKS, |s| s.max_chunks)
    }

    #[must_use]
    pub fn explain(&self) -> String {
        match (self.backend, self.spec()) {
            (Backend::Native, Some(spec)) => {
                let what = if self.kind == LinkKind::Container {
                    "folder or album"
                } else {
                    "file"
                };
                format!(
                    "Native {} {what} (Java {}), up to {} connection{}",
                    spec.name,
                    spec.java.join("/"),
                    spec.max_chunks,
                    if spec.max_chunks == 1 { "" } else { "s" }
                )
            }
            (Backend::Media, _) => "Media page handed to yt-dlp".to_owned(),
            _ => "Direct HTTP download (Java DirectHTTP); no host plugin matched".to_owned(),
        }
    }
}

#[must_use]
pub fn scheduling_host(url: &Url) -> Option<&str> {
    let host = url.host_str()?.trim_end_matches('.');
    Some(
        classify(url)
            .spec()
            .and_then(|s| (s.site_host)(url).or_else(|| s.domains.first().copied()))
            .unwrap_or(host),
    )
}

#[must_use]
pub fn unsupported_page(url: &Url) -> bool {
    use ProviderKind::{
        GoogleDrive, Katfile, Keep2Share, Kvs, KvsDemo, Lulustream, Mediafire, My3cloud,
        Rapidgator, Streamcash, Turbobit, Uploadrar, Xfs, YetiShare,
    };
    matches!(
        url.host_str().and_then(host_provider),
        Some(
            Uploadrar
                | Katfile
                | Lulustream
                | KvsDemo
                | Streamcash
                | My3cloud
                | GoogleDrive
                | Mediafire
                | Keep2Share
                | Turbobit
                | Rapidgator
                | Xfs
                | Kvs
                | YetiShare
        )
    ) && classify(url).backend != Backend::Native
}

#[must_use]
pub fn classify(url: &Url) -> Route {
    for spec in NATIVE {
        let kind = if (spec.file)(url) {
            LinkKind::File
        } else if (spec.container)(url) {
            LinkKind::Container
        } else {
            continue;
        };
        return Route {
            provider: spec.id,
            kind,
            backend: Backend::Native,
            id: (spec.link_id)(url),
        };
    }
    if is_passive_media(url) {
        return Route {
            provider: ProviderKind::Media,
            kind: LinkKind::Media,
            backend: Backend::Media,
            id: media_id(url),
        };
    }
    Route::direct()
}

#[must_use]
pub fn spec(provider: ProviderKind) -> Option<&'static Spec> {
    NATIVE.into_iter().find(|s| s.id == provider)
}

#[must_use]
pub fn host_provider(host: &str) -> Option<ProviderKind> {
    let host = host.trim_end_matches('.');
    NATIVE
        .into_iter()
        .find(|s| s.domains.iter().any(|d| on_domain(host, d)))
        .map(|s| s.id)
}

#[must_use]
pub fn passive_provider(host: &str) -> Option<ProviderKind> {
    let lower = host.trim_end_matches('.').to_ascii_lowercase();
    host_provider(&lower).or_else(|| {
        NATIVE
            .into_iter()
            .find(|s| (s.passive_host)(&lower))
            .map(|s| s.id)
    })
}

#[must_use]
pub fn on_domain(host: &str, domain: &str) -> bool {
    let Some(cut) = host.len().checked_sub(domain.len()) else {
        return false;
    };
    match (host.get(..cut), host.get(cut..)) {
        (Some(head), Some(tail)) if tail.eq_ignore_ascii_case(domain) => {
            head.is_empty() || (head.len() > 1 && head.ends_with('.'))
        }
        _ => false,
    }
}

#[must_use]
pub fn is_media_site(host: &str) -> bool {
    MEDIA_SITES.iter().any(|d| on_domain(host, d))
}

#[must_use]
pub fn is_passive_media(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    let lower = host.to_ascii_lowercase();
    let base = lower.strip_prefix("www.").unwrap_or(&lower);
    PASSIVE_MEDIA_HOSTS.contains(&base)
}

#[must_use]
pub fn media_id(url: &Url) -> Option<String> {
    if let Some((_, v)) = url.query_pairs().find(|(k, v)| k == "v" && !v.is_empty()) {
        return Some(format!("media:{v}"));
    }
    leaf(url).map(|s| format!("media:{s}"))
}

fn gofile_file(url: &Url) -> bool {
    gofile::is_entry(url).unwrap_or(false)
}

fn leaf(url: &Url) -> Option<&str> {
    url.path_segments()?.rfind(|s| !s.is_empty())
}

fn gofile_id(url: &Url) -> Option<String> {
    gofile::entry_id(url).or_else(|| leaf(url).map(|s| format!("gofile:{s}")))
}

fn bunkr_id(url: &Url) -> Option<String> {
    leaf(url).map(|s| format!("bunkr:{s}"))
}

fn filester_id(url: &Url) -> Option<String> {
    filester::link_id(url).or_else(|| leaf(url).map(|s| format!("filester:{s}")))
}

fn gofile_host(host: &str) -> bool {
    host.ends_with(".gofile.io")
}

fn bunkr_host(host: &str) -> bool {
    host.contains("bunkr")
}

fn no_hint(_: &str) -> bool {
    false
}

fn never(_: &Url) -> bool {
    false
}

fn uploadrar_file(url: &Url) -> bool {
    xfs::is_site_file(&xfs::UPLOADRAR, url)
}

fn katfile_file(url: &Url) -> bool {
    xfs::is_site_file(&xfs::KATFILE, url)
}

fn katfile_folder(url: &Url) -> bool {
    xfs::is_site_folder(&xfs::KATFILE, url)
}

fn lulustream_file(url: &Url) -> bool {
    xfs::is_site_file(&xfs::LULUSTREAM, url)
}

fn my3cloud_file(url: &Url) -> bool {
    xfs::is_site_file(&xfs::MY3CLOUD, url)
}

fn no_site_host(_: &Url) -> Option<&'static str> {
    None
}

fn cyberfile_site_file(url: &Url) -> bool {
    url.host_str()
        .is_some_and(|h| cyberfile::DOMAINS.iter().any(|d| on_domain(h, d)))
        && cyberfile::is_file(url)
}

fn cyberfile_site_collection(url: &Url) -> bool {
    url.host_str()
        .is_some_and(|h| cyberfile::DOMAINS.iter().any(|d| on_domain(h, d)))
        && cyberfile::is_collection(url)
}

fn kvs_demo_file(url: &Url) -> bool {
    url.host_str()
        .is_some_and(|h| kvs::DOMAINS.iter().any(|d| on_domain(h, d)))
        && kvs::is_file(url)
}
