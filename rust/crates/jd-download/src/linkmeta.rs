use crate::session_lock::{Handle, Session};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fmt, fs, io, path::Path};
use turso::{Connection, transaction::TransactionBehavior};
use url::Url;

pub const FILE: &str = "link_meta.db";
pub const VERSION: u32 = 1;
pub const ORIGINAL: &str = "original";
const RECORD_LIMIT: usize = 64 * 1024;
const TEXT_LIMIT: usize = 512;
const LINKS: &str = "CREATE TABLE link_meta (url TEXT PRIMARY KEY, record TEXT NOT NULL) STRICT";
const MEDIA: &str = "CREATE TABLE media_items (id INTEGER PRIMARY KEY CHECK (id > 0), \
    key TEXT NOT NULL UNIQUE, url TEXT NOT NULL, record TEXT NOT NULL) STRICT";
const TABLES: [&str; 2] = ["link_meta", "media_items"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Availability {
    #[default]
    Unknown,
    Online,
    Offline,
    Error,
}

impl Availability {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Online => "online",
            Self::Offline => "offline",
            Self::Error => "error",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checksum {
    pub kind: String,
    pub hex: String,
}

impl Checksum {
    #[must_use]
    pub fn new(kind: &str, hex: &str) -> Option<Self> {
        let expected = match kind {
            "md5" => 32,
            "sha256" => 64,
            _ => return None,
        };
        (hex.len() == expected && hex.bytes().all(|b| b.is_ascii_hexdigit())).then(|| Self {
            kind: kind.to_owned(),
            hex: hex.to_ascii_lowercase(),
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Media {
    pub extractor: String,
    pub media_id: String,
    pub title: String,
    pub uploader: Option<String>,
    pub duration_secs: Option<u64>,
    pub max_height: Option<u32>,
    pub playlist: Option<String>,
    pub playlist_index: Option<u32>,
    pub mixed_playlist: bool,
    pub estimated_bytes: Option<u64>,
    pub quality: String,
    pub audio: String,
    pub subtitles: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Meta {
    pub v: u32,
    pub name: Option<String>,
    pub size: Option<u64>,
    pub estimated: bool,
    pub package: Option<String>,
    pub folder: Option<String>,
    pub provider: String,
    pub provider_id: Option<String>,
    pub mime: Option<String>,
    pub availability: Availability,
    pub reason: Option<String>,
    pub checksum: Option<Checksum>,
    pub source: Option<String>,
    pub flagged: bool,
    pub variant: Option<String>,
    pub discovered_ms: u64,
    pub checked_ms: Option<u64>,
    pub media: Option<Media>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restriction: Option<crate::providers::Restriction>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MediaItem {
    pub id: u64,
    pub url: String,
    pub meta: Meta,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    InvalidPath,
    InvalidSchema,
    InvalidRecord,
    Database,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidPath => "expected a dedicated local link metadata database file",
            Self::InvalidSchema => "unsupported link metadata schema",
            Self::InvalidRecord => "invalid link metadata record",
            Self::Database => "link metadata database operation failed",
        })
    }
}

impl std::error::Error for Error {}

impl From<turso::Error> for Error {
    fn from(_: turso::Error) -> Self {
        Self::Database
    }
}

type Result<T> = std::result::Result<T, Error>;

#[must_use]
pub fn now_ms() -> u64 {
    std::time::SystemTime::UNIX_EPOCH
        .elapsed()
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn clean(value: Option<String>) -> Option<String> {
    value
        .map(|v| {
            v.chars()
                .filter(|c| !c.is_control())
                .take(TEXT_LIMIT)
                .collect::<String>()
                .trim()
                .to_owned()
        })
        .filter(|v| !v.is_empty())
}

#[must_use]
pub fn safe_source(url: &Url) -> Option<String> {
    (matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none())
    .then(|| url.as_str().to_owned())
}

#[must_use]
pub fn mime_of(name: &str) -> Option<&'static str> {
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "mp4" | "m4v" => "video/mp4",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "avi" => "video/x-msvideo",
        "ts" => "video/mp2t",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "flac" => "audio/flac",
        "ogg" | "opus" => "audio/ogg",
        "wav" => "audio/wav",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "zip" => "application/zip",
        "7z" => "application/x-7z-compressed",
        "rar" => "application/vnd.rar",
        "gz" | "tgz" => "application/gzip",
        "tar" => "application/x-tar",
        "pdf" => "application/pdf",
        "txt" => "text/plain",
        _ => return None,
    })
}

impl Meta {
    #[must_use]
    pub fn listed(provider: &str, name: Option<String>, size: Option<u64>) -> Self {
        let name = clean(name).filter(|n| crate::publish::validate_name(n).is_ok());
        let mime = name.as_deref().and_then(mime_of);
        Self {
            v: VERSION,
            variant: mime
                .filter(|m| m.starts_with("video/"))
                .map(|_| ORIGINAL.to_owned()),
            mime: mime.map(str::to_owned),
            name,
            size,
            provider: provider.to_owned(),
            discovered_ms: now_ms(),
            ..Self::default()
        }
    }

    #[must_use]
    pub fn with_folder(mut self, folder: &[String]) -> Self {
        let joined = folder.join("/");
        if !folder.is_empty() && crate::direct::relative_folder(&joined).is_some() {
            self.package = clean(Some(joined.clone()));
            self.folder = Some(joined);
        }
        self
    }

    #[must_use]
    pub fn online(mut self) -> Self {
        self.availability = Availability::Online;
        self.checked_ms = Some(self.discovered_ms);
        self
    }

    #[must_use]
    pub fn with_source(mut self, source: &Url) -> Self {
        self.source = safe_source(source);
        self
    }

    #[must_use]
    pub fn with_checksum(mut self, kind: &str, hex: Option<&str>) -> Self {
        if let Some(sum) = hex.and_then(|h| Checksum::new(kind, h)) {
            self.checksum = Some(sum);
        }
        self
    }

    #[must_use]
    pub fn sanitized(mut self) -> Self {
        self.v = VERSION;
        self.name = clean(self.name).filter(|n| crate::publish::validate_name(n).is_ok());
        self.package = clean(self.package);
        self.folder = self
            .folder
            .filter(|f| crate::direct::relative_folder(f).is_some());
        self.reason = clean(self.reason);
        self.variant = clean(self.variant);
        self.provider = clean(Some(self.provider)).unwrap_or_default();
        self.provider_id = clean(self.provider_id);
        self.mime = clean(self.mime);
        self.source = self
            .source
            .and_then(|s| Url::parse(&s).ok())
            .and_then(|u| safe_source(&u));
        if let Some(sum) = self.checksum.take() {
            self.checksum = Checksum::new(&sum.kind, &sum.hex);
        }
        if let Some(media) = self.media.as_mut() {
            media.title = clean(Some(std::mem::take(&mut media.title))).unwrap_or_default();
            media.uploader = clean(media.uploader.take());
            media.playlist = clean(media.playlist.take());
        }
        self
    }

    fn merged(self, previous: Option<Self>) -> Self {
        let Some(old) = previous else {
            return self;
        };
        Self {
            variant: self.variant.or(old.variant),
            discovered_ms: if old.discovered_ms == 0 {
                self.discovered_ms
            } else {
                old.discovered_ms
            },
            ..self
        }
    }
}

fn encode(meta: &Meta) -> Result<String> {
    let raw = serde_json::to_string(meta).map_err(|_| Error::InvalidRecord)?;
    if raw.len() > RECORD_LIMIT {
        return Err(Error::InvalidRecord);
    }
    Ok(raw)
}

fn decode(raw: &str) -> Result<Meta> {
    if raw.len() > RECORD_LIMIT {
        return Err(Error::InvalidRecord);
    }
    let meta: Meta = serde_json::from_str(raw).map_err(|_| Error::InvalidRecord)?;
    if meta.v > VERSION {
        return Err(Error::InvalidSchema);
    }
    Ok(meta.sanitized())
}

fn local_name(path: &Path) -> Result<&str> {
    let name = path.to_str().ok_or(Error::InvalidPath)?;
    if name.is_empty()
        || name == ":memory:"
        || name.starts_with("file:")
        || name.contains(['?', '#', '\0'])
    {
        return Err(Error::InvalidPath);
    }
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => Ok(name),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(name),
        _ => Err(Error::InvalidPath),
    }
}

async fn initialize(conn: &Connection) -> Result<()> {
    let version = conn
        .prepare("PRAGMA user_version")
        .await?
        .query_row(())
        .await?
        .get::<i64>(0)?;
    let mut rows = conn
        .query(
            "SELECT name FROM sqlite_schema WHERE type = 'table' ORDER BY name",
            (),
        )
        .await?;
    let mut names = Vec::new();
    while let Some(row) = rows.next().await? {
        names.push(row.get::<String>(0)?);
    }
    drop(rows);
    match version {
        0 if names.is_empty() => {
            conn.execute(LINKS, ()).await?;
            conn.execute(MEDIA, ()).await?;
            conn.execute("PRAGMA user_version = 1", ()).await?;
            Ok(())
        }
        1 if names == TABLES => Ok(()),
        _ => Err(Error::InvalidSchema),
    }
}

#[derive(Clone)]
pub struct MetaStore(String);

impl MetaStore {
    pub async fn open(path: &Path) -> Result<Self> {
        let store = Self(local_name(path)?.to_owned());
        let mut conn = store.connect().await?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        if let Err(error) = initialize(&tx).await {
            tx.finish().await?;
            return Err(error);
        }
        tx.commit().await?;
        Ok(store)
    }

    pub async fn existing(root: &Path) -> Result<Option<Self>> {
        let path = root.join(FILE);
        if !path.exists() {
            return Ok(None);
        }
        Self::open(&path).await.map(Some)
    }

    async fn connect(&self) -> Result<Handle> {
        Ok(Handle::new(Session::open(&self.0).await?)?)
    }

    pub async fn put_many(&self, items: &[(String, Meta)]) -> Result<usize> {
        if items.is_empty() {
            return Ok(0);
        }
        let encoded = items
            .iter()
            .map(|(url, meta)| Ok((url.clone(), meta.clone().sanitized())))
            .collect::<Result<Vec<_>>>()?;
        let mut previous = self.all().await?;
        let mut conn = self.connect().await?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        for (url, meta) in &encoded {
            let record = match encode(&meta.clone().merged(previous.remove(url))) {
                Ok(record) => record,
                Err(error) => {
                    tx.finish().await?;
                    return Err(error);
                }
            };
            tx.execute("DELETE FROM link_meta WHERE url = ?", [url.as_str()])
                .await?;
            tx.execute(
                "INSERT INTO link_meta (url, record) VALUES (?, ?)",
                (url.as_str(), record),
            )
            .await?;
        }
        tx.commit().await?;
        let _ = conn.execute("PRAGMA wal_checkpoint(TRUNCATE)", ()).await;
        Ok(encoded.len())
    }

    pub async fn variant(&self, url: &str) -> Result<Option<String>> {
        let conn = self.connect().await?;
        let mut rows = conn
            .query("SELECT record FROM link_meta WHERE url = ?", [url])
            .await?;
        let Some(row) = rows.next().await? else {
            return Ok(None);
        };
        Ok(decode(&row.get::<String>(0)?)?.variant)
    }

    pub async fn all(&self) -> Result<HashMap<String, Meta>> {
        let conn = self.connect().await?;
        let mut rows = conn.query("SELECT url, record FROM link_meta", ()).await?;
        let mut out = HashMap::new();
        while let Some(row) = rows.next().await? {
            if let Ok(meta) = decode(&row.get::<String>(1)?) {
                out.insert(row.get::<String>(0)?, meta);
            }
        }
        Ok(out)
    }

    pub async fn remove(&self, urls: &[String]) -> Result<()> {
        if urls.is_empty() {
            return Ok(());
        }
        let mut conn = self.connect().await?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        for url in urls {
            tx.execute("DELETE FROM link_meta WHERE url = ?", [url.as_str()])
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn add_media(&self, key: &str, url: &str, meta: &Meta) -> Result<Option<u64>> {
        let record = encode(&meta.clone().sanitized())?;
        let conn = self.connect().await?;
        let changed = conn
            .execute(
                "INSERT INTO media_items (key, url, record) VALUES (?, ?, ?) ON CONFLICT(key) DO NOTHING",
                (key, url, record),
            )
            .await?;
        if changed != 1 {
            return Ok(None);
        }
        let id = conn
            .prepare("SELECT id FROM media_items WHERE key = ?")
            .await?
            .query_row([key])
            .await?
            .get::<i64>(0)?;
        Ok(u64::try_from(id).ok())
    }

    pub async fn media(&self) -> Result<Vec<MediaItem>> {
        let conn = self.connect().await?;
        let mut rows = conn
            .query("SELECT id, url, record FROM media_items ORDER BY id", ())
            .await?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            let id = u64::try_from(row.get::<i64>(0)?).map_err(|_| Error::InvalidRecord)?;
            let url = row.get::<String>(1)?;
            if let Ok(meta) = decode(&row.get::<String>(2)?) {
                out.push(MediaItem { id, url, meta });
            }
        }
        Ok(out)
    }

    pub async fn update_media(&self, id: u64, meta: &Meta) -> Result<bool> {
        let record = encode(&meta.clone().sanitized())?;
        let conn = self.connect().await?;
        let id = i64::try_from(id).map_err(|_| Error::InvalidRecord)?;
        Ok(conn
            .execute(
                "UPDATE media_items SET record = ? WHERE id = ?",
                (record, id),
            )
            .await?
            == 1)
    }

    pub async fn remove_media(&self, ids: &[u64]) -> Result<usize> {
        let mut conn = self.connect().await?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        let mut removed = 0;
        for id in ids {
            let id = i64::try_from(*id).map_err(|_| Error::InvalidRecord)?;
            removed += usize::try_from(
                tx.execute("DELETE FROM media_items WHERE id = ?", [id])
                    .await?,
            )
            .unwrap_or_default();
        }
        tx.commit().await?;
        Ok(removed)
    }
}
