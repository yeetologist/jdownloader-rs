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
    Uploadrar,
    Katfile,
    Lulustream,
    KvsDemo,
    Streamcash,
    My3cloud,
    GoogleDrive,
    Mediafire,
    Keep2Share,
    Turbobit,
    Rapidgator,
    Xfs,
    Kvs,
    YetiShare,
    Templates,
    Hosts,
    Decrypters,
    Media,
}

impl Provider {
    #[must_use]
    pub fn classify(url: &str) -> Self {
        let Ok(parsed) = Url::parse(url) else {
            return Self::Direct;
        };
        let route = crate::providers::classify(&parsed);
        if route.backend == crate::providers::Backend::Native {
            return route.provider.into();
        }
        parsed
            .host_str()
            .and_then(crate::providers::passive_provider)
            .map_or(Self::Direct, Self::from)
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
            Self::Uploadrar => "uploadrar",
            Self::Katfile => "katfile",
            Self::Lulustream => "lulustream",
            Self::KvsDemo => "kvs-demo",
            Self::Streamcash => "streamcash",
            Self::My3cloud => "my3cloud",
            Self::GoogleDrive => "google_drive",
            Self::Mediafire => "mediafire",
            Self::Keep2Share => "keep2share",
            Self::Turbobit => "turbobit",
            Self::Rapidgator => "rapidgator",
            Self::Xfs => "xfs",
            Self::Kvs => "kvs",
            Self::YetiShare => "yetishare",
            Self::Templates => "templates",
            Self::Hosts => "hosts",
            Self::Decrypters => "decrypters",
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
            "uploadrar" => Some(Self::Uploadrar),
            "katfile" => Some(Self::Katfile),
            "lulustream" => Some(Self::Lulustream),
            "kvs-demo" | "kvs_demo" => Some(Self::KvsDemo),
            "streamcash" => Some(Self::Streamcash),
            "my3cloud" => Some(Self::My3cloud),
            "google_drive" | "google-drive" | "googledrive" => Some(Self::GoogleDrive),
            "mediafire" => Some(Self::Mediafire),
            "keep2share" | "k2s" => Some(Self::Keep2Share),
            "turbobit" => Some(Self::Turbobit),
            "rapidgator" => Some(Self::Rapidgator),
            "xfs" => Some(Self::Xfs),
            "kvs" => Some(Self::Kvs),
            "yetishare" | "yeti-share" | "yeti_share" => Some(Self::YetiShare),
            "templates" => Some(Self::Templates),
            "hosts" => Some(Self::Hosts),
            "decrypters" => Some(Self::Decrypters),
            "media" => Some(Self::Media),
            _ => None,
        }
    }
}

impl From<crate::collection::ProviderKind> for Provider {
    fn from(kind: crate::collection::ProviderKind) -> Self {
        use crate::collection::ProviderKind as Kind;
        match kind {
            Kind::Direct => Self::Direct,
            Kind::GoFile => Self::GoFile,
            Kind::Bunkr => Self::Bunkr,
            Kind::Pixeldrain => Self::Pixeldrain,
            Kind::Filester => Self::Filester,
            Kind::Cyberfile => Self::Cyberfile,
            Kind::Uploadrar => Self::Uploadrar,
            Kind::Katfile => Self::Katfile,
            Kind::Lulustream => Self::Lulustream,
            Kind::KvsDemo => Self::KvsDemo,
            Kind::Streamcash => Self::Streamcash,
            Kind::My3cloud => Self::My3cloud,
            Kind::GoogleDrive => Self::GoogleDrive,
            Kind::Mediafire => Self::Mediafire,
            Kind::Keep2Share => Self::Keep2Share,
            Kind::Turbobit => Self::Turbobit,
            Kind::Rapidgator => Self::Rapidgator,
            Kind::Xfs => Self::Xfs,
            Kind::Kvs => Self::Kvs,
            Kind::YetiShare => Self::YetiShare,
            Kind::Templates => Self::Templates,
            Kind::Hosts => Self::Hosts,
            Kind::Decrypters => Self::Decrypters,
            Kind::Media => Self::Media,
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
