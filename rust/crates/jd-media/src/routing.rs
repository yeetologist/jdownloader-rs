use jd_download::{collection::ProviderKind, providers};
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
    NativeProvider,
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
            Self::NativeGoFile | Self::NativeBunkr | Self::NativeProvider | Self::NativeDirect
        )
    }
}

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
    if let Some(native) = native_route(url) {
        return native;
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
    native_route(url).unwrap_or(RouteDecision::NativeDirect)
}

fn native_route(url: &Url) -> Option<RouteDecision> {
    Some(
        match url.host_str().and_then(providers::passive_provider)? {
            ProviderKind::GoFile => RouteDecision::NativeGoFile,
            ProviderKind::Bunkr => RouteDecision::NativeBunkr,
            _ => RouteDecision::NativeProvider,
        },
    )
}

fn is_known_media_host(url: &Url) -> bool {
    url.host_str().is_some_and(providers::is_media_site)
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
