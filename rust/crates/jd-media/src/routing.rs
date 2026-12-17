use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteMode {
    #[default]
    Auto,
    Native,
    Media,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteDecision {
    NativeGoFile,
    NativeBunkr,
    NativeDirect,
    MediaSite,
    MediaManifest,
    MediaPlaylist,
    Unknown,
}

impl RouteDecision {
    #[must_use]
    pub const fn uses_media_engine(self) -> bool {
        matches!(
            self,
            Self::MediaSite | Self::MediaManifest | Self::MediaPlaylist
        )
    }

    #[must_use]
    pub const fn uses_native_engine(self) -> bool {
        matches!(
            self,
            Self::NativeGoFile | Self::NativeBunkr | Self::NativeDirect
        )
    }
}

const KNOWN_MEDIA_HOSTS: &[&str] = &[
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

const DIRECT_FILE_EXTENSIONS: &[&str] = &[
    ".zip", ".7z", ".rar", ".tar", ".gz", ".xz", ".bz2", ".zst", ".iso", ".img", ".exe", ".msi",
    ".dmg", ".pkg", ".deb", ".rpm", ".apk", ".pdf", ".epub", ".bin", ".sha256", ".txt", ".json",
    ".csv", ".png", ".jpg", ".jpeg", ".webp", ".gif",
];

const MANIFEST_EXTENSIONS: &[&str] = &[".m3u8", ".mpd", ".f4m", ".ism"];

#[must_use]
pub fn classify_url(url: &Url, mode: RouteMode) -> RouteDecision {
    match mode {
        RouteMode::Native => return classify_native_only(url),
        RouteMode::Media => {
            if is_manifest_url(url) {
                return RouteDecision::MediaManifest;
            }
            if is_playlist_url(url) {
                return RouteDecision::MediaPlaylist;
            }
            return RouteDecision::MediaSite;
        }
        RouteMode::Auto => {}
    }
    if is_gofile_host(url) {
        return RouteDecision::NativeGoFile;
    }
    if is_bunkr_host(url) {
        return RouteDecision::NativeBunkr;
    }
    if is_manifest_url(url) {
        return RouteDecision::MediaManifest;
    }
    if is_known_media_host(url) {
        if is_playlist_url(url) {
            return RouteDecision::MediaPlaylist;
        }
        return RouteDecision::MediaSite;
    }
    if has_direct_file_extension(url) {
        return RouteDecision::NativeDirect;
    }
    RouteDecision::Unknown
}

fn classify_native_only(url: &Url) -> RouteDecision {
    if is_gofile_host(url) {
        RouteDecision::NativeGoFile
    } else if is_bunkr_host(url) {
        RouteDecision::NativeBunkr
    } else {
        RouteDecision::NativeDirect
    }
}

fn host_matches(host: &str, domain: &str) -> bool {
    host.eq_ignore_ascii_case(domain) || host.to_ascii_lowercase().ends_with(&format!(".{domain}"))
}

fn is_gofile_host(url: &Url) -> bool {
    url.host_str().is_some_and(|h| host_matches(h, "gofile.io"))
}

fn is_bunkr_host(url: &Url) -> bool {
    url.host_str().is_some_and(|h| {
        let lower = h.to_ascii_lowercase();
        lower == "bunkr.si"
            || lower.ends_with(".bunkr.si")
            || lower.starts_with("bunkr.")
            || lower.contains(".bunkr.")
            || lower.starts_with("bunkrr.")
            || lower.contains(".bunkrr.")
    })
}

fn is_known_media_host(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    KNOWN_MEDIA_HOSTS
        .iter()
        .any(|domain| host_matches(host, domain))
}

#[must_use]
pub fn is_manifest_url(url: &Url) -> bool {
    let path = url.path().to_ascii_lowercase();
    MANIFEST_EXTENSIONS.iter().any(|ext| path.ends_with(ext))
}

#[must_use]
pub fn is_playlist_url(url: &Url) -> bool {
    let path = url.path().to_ascii_lowercase();
    if path.contains("/playlist") || path.contains("/sets/") || path.contains("/channel/") {
        return true;
    }
    url.query_pairs().any(|(k, v)| k == "list" && !v.is_empty())
}

#[must_use]
pub fn is_mixed_video_and_playlist(url: &Url) -> bool {
    let has_list = url.query_pairs().any(|(k, v)| k == "list" && !v.is_empty());
    let has_video = url.query_pairs().any(|(k, v)| k == "v" && !v.is_empty());
    has_list && has_video
}

fn has_direct_file_extension(url: &Url) -> bool {
    let path = url.path().to_ascii_lowercase();
    DIRECT_FILE_EXTENSIONS.iter().any(|ext| path.ends_with(ext))
}
