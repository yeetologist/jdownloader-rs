use crate::allowlist::{
    DEFAULT_FIREFOX_EXTENSION_ID, validate_chromium_origin, validate_firefox_id,
};
use serde::Serialize;

pub const HOST_NAME: &str = "com.jdownloader_rs.companion";
pub const HOST_DESCRIPTION: &str = "JDownloader Rust Native Messaging companion host";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserTarget {
    Brave,
    Chromium,
    Chrome,
    Firefox,
}

#[derive(Debug, thiserror::Error)]
pub enum TemplateError {
    #[error("at least one valid allowlisted extension id or origin is required")]
    EmptyAllowlist,
    #[error("invalid Chromium origin in template: {0}")]
    InvalidChromiumOrigin(String),
    #[error("invalid Firefox extension id in template: {0}")]
    InvalidFirefoxId(String),
    #[error("failed to serialize manifest template: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Serialize)]
struct ChromiumManifest<'a> {
    name: &'a str,
    description: &'a str,
    path: &'a str,
    #[serde(rename = "type")]
    host_type: &'a str,
    allowed_origins: &'a [String],
}

#[derive(Serialize)]
struct FirefoxManifest<'a> {
    name: &'a str,
    description: &'a str,
    path: &'a str,
    #[serde(rename = "type")]
    host_type: &'a str,
    allowed_extensions: &'a [String],
}

pub fn render_chromium_manifest(
    host_path: &str,
    allowed_origins: &[String],
) -> Result<String, TemplateError> {
    if allowed_origins.is_empty() {
        return Err(TemplateError::EmptyAllowlist);
    }
    for origin in allowed_origins {
        validate_chromium_origin(origin)
            .map_err(|_| TemplateError::InvalidChromiumOrigin(origin.clone()))?;
    }
    let manifest = ChromiumManifest {
        name: HOST_NAME,
        description: HOST_DESCRIPTION,
        path: host_path,
        host_type: "stdio",
        allowed_origins,
    };
    Ok(serde_json::to_string_pretty(&manifest)?)
}

pub fn render_firefox_manifest(
    host_path: &str,
    allowed_extensions: &[String],
) -> Result<String, TemplateError> {
    let defaults = vec![DEFAULT_FIREFOX_EXTENSION_ID.to_owned()];
    let entries = if allowed_extensions.is_empty() {
        &defaults
    } else {
        allowed_extensions
    };
    for id in entries {
        validate_firefox_id(id).map_err(|_| TemplateError::InvalidFirefoxId(id.clone()))?;
    }
    let manifest = FirefoxManifest {
        name: HOST_NAME,
        description: HOST_DESCRIPTION,
        path: host_path,
        host_type: "stdio",
        allowed_extensions: entries,
    };
    Ok(serde_json::to_string_pretty(&manifest)?)
}

#[must_use]
pub fn user_manifest_paths(target: BrowserTarget) -> (&'static str, &'static str, &'static str) {
    match target {
        BrowserTarget::Brave => (
            "~/.config/BraveSoftware/Brave-Browser/NativeMessagingHosts/com.jdownloader_rs.companion.json",
            "~/Library/Application Support/BraveSoftware/Brave-Browser/NativeMessagingHosts/com.jdownloader_rs.companion.json",
            "HKCU\\Software\\Google\\Chrome\\NativeMessagingHosts\\com.jdownloader_rs.companion",
        ),
        BrowserTarget::Chromium => (
            "~/.config/chromium/NativeMessagingHosts/com.jdownloader_rs.companion.json",
            "~/Library/Application Support/Chromium/NativeMessagingHosts/com.jdownloader_rs.companion.json",
            "HKCU\\Software\\Chromium\\NativeMessagingHosts\\com.jdownloader_rs.companion",
        ),
        BrowserTarget::Chrome => (
            "~/.config/google-chrome/NativeMessagingHosts/com.jdownloader_rs.companion.json",
            "~/Library/Application Support/Google/Chrome/NativeMessagingHosts/com.jdownloader_rs.companion.json",
            "HKCU\\Software\\Google\\Chrome\\NativeMessagingHosts\\com.jdownloader_rs.companion",
        ),
        BrowserTarget::Firefox => (
            "~/.mozilla/native-messaging-hosts/com.jdownloader_rs.companion.json",
            "~/Library/Application Support/Mozilla/NativeMessagingHosts/com.jdownloader_rs.companion.json",
            "HKCU\\Software\\Mozilla\\NativeMessagingHosts\\com.jdownloader_rs.companion",
        ),
    }
}
