use crate::{
    plugin::{Error, Plan, Plugin},
    publish::validate_name,
};
use jd_form::{cancel::CancelToken, destination::validate};
use reqwest::Url;
use std::{fmt, fs, io, path::Path, time::Duration};
use turso::{Builder, Connection, Database, transaction::TransactionBehavior};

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
}

impl fmt::Display for InboxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidPath => "expected a dedicated local inbox file",
            Self::InvalidSchema => "unsupported inbox schema",
            Self::InvalidUrl => "expected HTTP(S) URL without credentials, query or fragment",
            Self::Corrupt => "invalid stored inbox link",
            Self::Database => "inbox database operation failed",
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

pub struct Inbox(Database);

impl Inbox {
    pub async fn open(path: &Path) -> Result<Self, InboxError> {
        let name = local_name(path)?;
        let inbox = Self(Builder::new_local(name).build().await?);
        let mut conn = inbox.connect()?;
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

    pub(crate) fn connect(&self) -> Result<Connection, InboxError> {
        let conn = self.0.connect()?;
        conn.busy_timeout(Duration::from_secs(2))?;
        Ok(conn)
    }

    pub async fn insert(&self, url: &Url) -> Result<bool, InboxError> {
        if !Direct.matches(url) {
            return Err(InboxError::InvalidUrl);
        }
        let changed = self
            .connect()?
            .execute(
                "INSERT INTO inbox_links (url) VALUES (?) ON CONFLICT(url) DO NOTHING",
                [url.as_str()],
            )
            .await?;
        Ok(changed == 1)
    }

    pub async fn list(&self) -> Result<Vec<Url>, InboxError> {
        let conn = self.connect()?;
        let mut rows = conn
            .query("SELECT url FROM inbox_links ORDER BY id", ())
            .await?;
        let mut urls = Vec::new();
        while let Some(row) = rows.next().await? {
            let stored = row.get::<String>(0)?;
            let url = Url::parse(&stored).map_err(|_| InboxError::Corrupt)?;
            if url.as_str() != stored || !Direct.matches(&url) {
                return Err(InboxError::Corrupt);
            }
            urls.push(url);
        }
        Ok(urls)
    }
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
            conn.execute("PRAGMA user_version = 1", ()).await?;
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
        }
        _ => return Err(InboxError::InvalidSchema),
    }
    Ok(())
}
