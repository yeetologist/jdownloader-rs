pub mod disk;
pub mod history;
pub mod identity;
pub mod profiles;
pub mod troubleshoot;

use url::Url;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Provider {
    Direct,
    GoFile,
    Bunkr,
    Pixeldrain,
    Filester,
    Cyberfile,
    Media,
}

impl Provider {
    #[must_use]
    pub fn classify(url: &str) -> Self {
        let Ok(parsed) = Url::parse(url) else {
            return Self::Direct;
        };
        if crate::pixeldrain::is_entry(&parsed) || crate::pixeldrain::is_expandable(&parsed) {
            return Self::Pixeldrain;
        }
        if crate::filester::is_file(&parsed) || crate::filester::is_folder(&parsed) {
            return Self::Filester;
        }
        if crate::cyberfile::is_supported(&parsed) {
            return Self::Cyberfile;
        }
        if crate::gofile::is_share(&parsed) || crate::gofile::is_entry(&parsed).unwrap_or(false) {
            return Self::GoFile;
        }
        if crate::grab::is_file_page(&parsed) || crate::grab::is_album(&parsed) {
            return Self::Bunkr;
        }
        if let Some(host) = parsed.host_str().map(str::to_ascii_lowercase) {
            if host == "gofile.io" || host.ends_with(".gofile.io") {
                return Self::GoFile;
            }
            if host.contains("bunkr") {
                return Self::Bunkr;
            }
            if host == "pixeldrain.com"
                || host.ends_with(".pixeldrain.com")
                || host == "pixeldrain.eu.cc"
                || host.ends_with(".pixeldrain.eu.cc")
            {
                return Self::Pixeldrain;
            }
            if host == "filester.me" || host.ends_with(".filester.me") {
                return Self::Filester;
            }
            if crate::cyberfile::media_host(&host) {
                return Self::Cyberfile;
            }
        }
        Self::Direct
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::GoFile => "gofile",
            Self::Bunkr => "bunkr",
            Self::Pixeldrain => "pixeldrain",
            Self::Filester => "filester",
            Self::Cyberfile => "cyberfile",
            Self::Media => "media",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "direct" => Some(Self::Direct),
            "gofile" => Some(Self::GoFile),
            "bunkr" => Some(Self::Bunkr),
            "pixeldrain" => Some(Self::Pixeldrain),
            "filester" => Some(Self::Filester),
            "cyberfile" => Some(Self::Cyberfile),
            "media" => Some(Self::Media),
            _ => None,
        }
    }
}

#[must_use]
pub fn sanitize_url(raw: &str) -> String {
    let Ok(mut url) = Url::parse(raw) else {
        return String::from("invalid-url");
    };
    let _ = url.set_username("");
    let _ = url.set_password(None);
    url.set_query(None);
    url.set_fragment(None);
    url.into()
}

pub(crate) fn write_atomic(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let parent = path
        .parent()
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "missing parent"))?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(data)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}
