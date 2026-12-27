use crate::{
    plugin::{Error, Plan, Plugin},
    publish::validate_name,
    session_lock::{Handle, Session},
};
use jd_form::{cancel::CancelToken, destination::validate};
use reqwest::Url;
use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
};
use turso::{Connection, transaction::TransactionBehavior};

pub struct Direct;

impl Plugin for Direct {
    fn id(&self) -> &'static str {
        "direct"
    }

    fn priority(&self) -> i32 {
        i32::MIN
    }

    fn matches(&self, url: &Url) -> bool {
        url.query().is_none()
            && url.fragment().is_none()
            && validate(url.as_str()).is_ok_and(|checked| checked == *url)
    }

    fn resolve(&self, url: &Url, token: &CancelToken) -> Result<Plan, Error> {
        if token.is_cancelled() {
            return Err(Error::Cancelled);
        }
        if !self.matches(url) {
            return Err(Error::InvalidUrl);
        }
        Ok(Plan {
            url: url.clone(),
            filename: filename(url),
        })
    }
}

fn filename(url: &Url) -> Option<String> {
    let leaf = url.path_segments()?.next_back()?;
    let mut bytes = leaf.bytes();
    let mut decoded = Vec::with_capacity(leaf.len());
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let mut digit = || char::from(bytes.next()?).to_digit(16);
            decoded.push(u8::try_from(digit()? * 16 + digit()?).ok()?);
        } else {
            decoded.push(byte);
        }
    }
    let name = String::from_utf8(decoded).ok()?;
    if name.starts_with(['.', '-']) || name.contains('%') {
        return None;
    }
    validate_name(&name).ok()?;
    Some(name)
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum InboxError {
    InvalidPath,
    InvalidSchema,
    InvalidUrl,
    Corrupt,
    Database,
    InvalidFolder,
}

impl fmt::Display for InboxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidPath => "expected a dedicated local inbox file",
            Self::InvalidSchema => "unsupported inbox schema",
            Self::InvalidUrl => "expected HTTP(S) URL without credentials, query or fragment",
            Self::Corrupt => "invalid stored inbox link",
            Self::Database => "inbox database operation failed",
            Self::InvalidFolder => "expected a relative folder of safe names",
        })
    }
}

impl std::error::Error for InboxError {}

impl From<turso::Error> for InboxError {
    fn from(_: turso::Error) -> Self {
        Self::Database
    }
}

const LINKS: &str = "CREATE TABLE inbox_links (id INTEGER PRIMARY KEY CHECK (id > 0), \
    url TEXT NOT NULL) STRICT";
const UNIQUE_URL: &str = "CREATE UNIQUE INDEX inbox_url ON inbox_links (url)";
const FOLDERS: &str = "CREATE TABLE inbox_folders (link INTEGER PRIMARY KEY, \
    folder TEXT NOT NULL) STRICT";

pub struct Inbox(String);

impl Inbox {
    pub async fn open(path: &Path) -> Result<Self, InboxError> {
        let inbox = Self(local_name(path)?.to_owned());
        let mut conn = inbox.connect().await?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        if let Err(error) = initialize(&tx).await {
            tx.finish().await?;
            return Err(error);
        }
        tx.commit().await?;
        Ok(inbox)
    }

    pub(crate) async fn connect(&self) -> Result<Handle, InboxError> {
        Ok(Handle::new(Session::open(&self.0).await?)?)
    }

    pub async fn insert(&self, url: &Url) -> Result<bool, InboxError> {
        self.insert_in(url, None).await
    }

    pub async fn insert_in(&self, url: &Url, folder: Option<&str>) -> Result<bool, InboxError> {
        if !inbox_allowed(url) {
            return Err(InboxError::InvalidUrl);
        }
        if folder.is_some_and(|f| relative_folder(f).is_none()) {
            return Err(InboxError::InvalidFolder);
        }
        let conn = self.connect().await?;
        let changed = conn
            .execute(
                "INSERT INTO inbox_links (url) VALUES (?) ON CONFLICT(url) DO NOTHING",
                [url.as_str()],
            )
            .await?;
        if changed == 1
            && let Some(folder) = folder
        {
            conn.execute(
                "INSERT INTO inbox_folders (link, folder) SELECT id, ? FROM inbox_links WHERE url = ?",
                (folder, url.as_str()),
            )
            .await?;
        }
        Ok(changed == 1)
    }

    pub async fn insert_many(&self, items: &[(Url, Option<String>)]) -> Result<usize, InboxError> {
        for (url, folder) in items {
            if !inbox_allowed(url) {
                return Err(InboxError::InvalidUrl);
            }
            if folder
                .as_deref()
                .is_some_and(|f| relative_folder(f).is_none())
            {
                return Err(InboxError::InvalidFolder);
            }
        }
        let mut conn = self.connect().await?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        let mut added = 0;
        for (url, folder) in items {
            let changed = match insert_row(&tx, url, folder.as_deref()).await {
                Ok(changed) => changed,
                Err(error) => {
                    tx.finish().await?;
                    return Err(error);
                }
            };
            added += usize::from(changed);
        }
        tx.commit().await?;
        if added > 0 {
            let _ = conn.execute("PRAGMA wal_checkpoint(TRUNCATE)", ()).await;
        }
        Ok(added)
    }

    pub async fn folders(&self) -> Result<Vec<Option<PathBuf>>, InboxError> {
        let conn = self.connect().await?;
        let mut rows = conn
            .query(
                "SELECT f.folder FROM inbox_links l LEFT JOIN inbox_folders f ON f.link = l.id ORDER BY l.id",
                (),
            )
            .await?;
        let mut folders = Vec::new();
        while let Some(row) = rows.next().await? {
            folders.push(match row.get::<Option<String>>(0)? {
                Some(raw) => Some(relative_folder(&raw).ok_or(InboxError::Corrupt)?),
                None => None,
            });
        }
        Ok(folders)
    }

    pub async fn list(&self) -> Result<Vec<Url>, InboxError> {
        let conn = self.connect().await?;
        let mut rows = conn
            .query("SELECT url FROM inbox_links ORDER BY id", ())
            .await?;
        let mut urls = Vec::new();
        while let Some(row) = rows.next().await? {
            let stored = row.get::<String>(0)?;
            let url = Url::parse(&stored).map_err(|_| InboxError::Corrupt)?;
            if url.as_str() != stored || !inbox_allowed(&url) {
                return Err(InboxError::Corrupt);
            }
            urls.push(url);
        }
        Ok(urls)
    }
}

async fn insert_row(
    conn: &Connection,
    url: &Url,
    folder: Option<&str>,
) -> Result<bool, InboxError> {
    let changed = conn
        .execute(
            "INSERT INTO inbox_links (url) VALUES (?) ON CONFLICT(url) DO NOTHING",
            [url.as_str()],
        )
        .await?;
    if changed == 1
        && let Some(folder) = folder
    {
        conn.execute(
            "INSERT INTO inbox_folders (link, folder) SELECT id, ? FROM inbox_links WHERE url = ?",
            (folder, url.as_str()),
        )
        .await?;
    }
    Ok(changed == 1)
}

fn inbox_allowed(url: &Url) -> bool {
    Direct.matches(url)
        || crate::pixeldrain::is_alt_album(url)
        || crate::pixeldrain::is_list(url)
        || crate::pixeldrain::has_selected_item(url)
        || crate::googledrive::is_supported(url)
        || crate::mediafire::is_supported(url)
        || crate::templates::is_file(url)
        || crate::hosts::is_file(url)
}

#[must_use]
pub fn relative_folder(raw: &str) -> Option<PathBuf> {
    let parts: Vec<&str> = raw.split('/').collect();
    let safe = |name: &&str| {
        !name.starts_with(['.', '-']) && !name.contains(['%', '\\']) && validate_name(name).is_ok()
    };
    (!parts.is_empty() && parts.len() <= 16 && parts.iter().all(safe))
        .then(|| parts.iter().collect())
}

fn local_name(path: &Path) -> Result<&str, InboxError> {
    let name = path.to_str().ok_or(InboxError::InvalidPath)?;
    if name.is_empty()
        || name == ":memory:"
        || name.starts_with("file:")
        || name.contains(['?', '#', '\0'])
        || name.contains("://")
    {
        return Err(InboxError::InvalidPath);
    }
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => Ok(name),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            for suffix in ["-wal", "-shm", "-journal"] {
                if Path::new(&format!("{name}{suffix}"))
                    .try_exists()
                    .map_err(|_| InboxError::InvalidPath)?
                {
                    return Err(InboxError::InvalidPath);
                }
            }
            Ok(name)
        }
        _ => Err(InboxError::InvalidPath),
    }
}

async fn initialize(conn: &Connection) -> Result<(), InboxError> {
    let version = conn
        .prepare("PRAGMA user_version")
        .await?
        .query_row(())
        .await?
        .get::<i64>(0)?;
    let mut schema = conn
        .query("SELECT sql FROM sqlite_schema ORDER BY name", ())
        .await?;
    match version {
        0 if schema.next().await?.is_none() => {
            drop(schema);
            conn.execute(LINKS, ()).await?;
            conn.execute(UNIQUE_URL, ()).await?;
            conn.execute(FOLDERS, ()).await?;
            conn.execute("PRAGMA user_version = 2", ()).await?;
        }
        1 => {
            for expected in [LINKS, UNIQUE_URL] {
                let row = schema.next().await?.ok_or(InboxError::InvalidSchema)?;
                if row.get::<String>(0)? != expected {
                    return Err(InboxError::InvalidSchema);
                }
            }
            if schema.next().await?.is_some() {
                return Err(InboxError::InvalidSchema);
            }
            drop(schema);
            conn.execute(FOLDERS, ()).await?;
            conn.execute("PRAGMA user_version = 2", ()).await?;
        }
        2 => {
            for expected in [FOLDERS, LINKS, UNIQUE_URL] {
                let row = schema.next().await?.ok_or(InboxError::InvalidSchema)?;
                if row.get::<String>(0)? != expected {
                    return Err(InboxError::InvalidSchema);
                }
            }
            if schema.next().await?.is_some() {
                return Err(InboxError::InvalidSchema);
            }
        }
        _ => return Err(InboxError::InvalidSchema),
    }
    Ok(())
}
