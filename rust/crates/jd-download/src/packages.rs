use crate::{
    checkpoint::JobId,
    session_lock::{Handle, Session},
};
use std::{
    collections::HashMap,
    fmt, fs, io,
    path::{Component, Path, PathBuf},
};
use turso::{Connection, Row, transaction::TransactionBehavior};

const PACKAGES: &str = "CREATE TABLE packages (name TEXT NOT NULL, folder TEXT NOT NULL, \
    priority INTEGER NOT NULL) STRICT";
const NAMES: &str = "CREATE UNIQUE INDEX package_names ON packages (name)";
const BINDINGS: &str =
    "CREATE TABLE package_bindings (job INTEGER PRIMARY KEY, name TEXT NOT NULL) STRICT";
const BINDING_NAMES: &str = "CREATE INDEX package_binding_names ON package_bindings (name)";

#[derive(Clone, Eq, PartialEq)]
pub struct Package {
    pub name: String,
    pub folder: PathBuf,
    pub priority: i32,
}

impl fmt::Debug for Package {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Package")
            .field("priority", &self.priority)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Eq, PartialEq)]
pub enum Error {
    InvalidPath,
    InvalidSchema,
    InvalidName,
    InvalidFolder,
    Duplicate,
    Missing,
    Bound,
    MissingBinding,
    Corrupt,
    Database,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidPath => "expected a dedicated local package database file",
            Self::InvalidSchema => "unsupported package schema",
            Self::InvalidName => "invalid package name",
            Self::InvalidFolder => "expected an absolute package folder without parent traversal",
            Self::Duplicate => "package name already exists",
            Self::Missing => "package not found",
            Self::Bound => "package still has bound jobs",
            Self::MissingBinding => "package binding not found",
            Self::Corrupt => "invalid stored package or binding",
            Self::Database => "package database operation failed",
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

#[derive(Clone)]
pub struct Packages(String);

impl Packages {
    pub async fn open(path: &Path) -> Result<Self> {
        let packages = Self(local_name(path)?.to_owned());
        packages.write(initialize).await?;
        Ok(packages)
    }

    async fn connect(&self) -> Result<Handle> {
        Ok(Handle::new(Session::open(&self.0).await?)?)
    }

    async fn write(&self, apply: impl AsyncFnOnce(&Connection) -> Result<()>) -> Result<()> {
        let mut conn = self.connect().await?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        if let Err(error) = apply(&tx).await {
            tx.finish().await?;
            return Err(error);
        }
        tx.commit().await?;
        conn.compact().await;
        Ok(())
    }

    pub async fn add(&self, package: &Package) -> Result<()> {
        let folder = package.validate()?;
        let changed = self
            .connect()
            .await?
            .execute(
                "INSERT INTO packages (name, folder, priority) VALUES (?, ?, ?) \
                 ON CONFLICT(name) DO NOTHING",
                (package.name.as_str(), folder, i64::from(package.priority)),
            )
            .await?;
        if changed == 0 {
            return Err(Error::Duplicate);
        }
        Ok(())
    }

    pub async fn edit(&self, name: &str, replacement: &Package) -> Result<()> {
        validate_name(name)?;
        let folder = replacement.validate()?;
        let target = replacement.name.as_str();
        self.write(async |conn| {
            if name != target
                && exists(conn, "SELECT 1 FROM packages WHERE name = ?", target).await?
            {
                return Err(Error::Duplicate);
            }
            let changed = conn
                .execute(
                    "UPDATE packages SET name = ?, folder = ?, priority = ? WHERE name = ?",
                    (target, folder, i64::from(replacement.priority), name),
                )
                .await?;
            if changed == 0 {
                return Err(Error::Missing);
            }
            if name != target {
                conn.execute(
                    "UPDATE package_bindings SET name = ? WHERE name = ?",
                    (target, name),
                )
                .await?;
            }
            Ok(())
        })
        .await
    }

    pub async fn remove(&self, name: &str) -> Result<()> {
        validate_name(name)?;
        self.write(async |conn| {
            if exists(
                conn,
                "SELECT 1 FROM package_bindings WHERE name = ? LIMIT 1",
                name,
            )
            .await?
            {
                return Err(Error::Bound);
            }
            let changed = conn
                .execute("DELETE FROM packages WHERE name = ?", [name])
                .await?;
            if changed == 0 {
                return Err(Error::Missing);
            }
            Ok(())
        })
        .await
    }

    pub async fn list(&self) -> Result<Vec<Package>> {
        let conn = self.connect().await?;
        let mut rows = conn
            .query(
                "SELECT name, folder, priority FROM packages ORDER BY priority DESC, name ASC",
                (),
            )
            .await?;
        let mut packages = Vec::new();
        while let Some(row) = rows.next().await? {
            packages.push(decode(&row)?);
        }
        Ok(packages)
    }

    pub async fn bind(&self, id: JobId, name: &str) -> Result<()> {
        validate_name(name)?;
        let changed = self.connect().await?.execute(
            "INSERT INTO package_bindings (job, name) SELECT ?, name FROM packages WHERE name = ? \
             ON CONFLICT(job) DO UPDATE SET name = excluded.name",
            (id.0.cast_signed(), name),
        ).await?;
        if changed == 0 {
            return Err(Error::Missing);
        }
        Ok(())
    }

    pub async fn unbind(&self, id: JobId) -> Result<()> {
        self.write(async |conn| {
            let changed = conn
                .execute(
                    "DELETE FROM package_bindings WHERE job = ?",
                    [id.0.cast_signed()],
                )
                .await?;
            if changed == 0 {
                return Err(Error::MissingBinding);
            }
            Ok(())
        })
        .await
    }

    pub async fn assignments(&self) -> Result<HashMap<JobId, Package>> {
        let conn = self.connect().await?;
        let mut rows = conn
            .query(
                "SELECT p.name, p.folder, p.priority, b.job FROM package_bindings b \
                 LEFT JOIN packages p ON p.name = b.name",
                (),
            )
            .await?;
        let mut assignments = HashMap::new();
        while let Some(row) = rows.next().await? {
            let id = JobId(row.get::<i64>(3)?.cast_unsigned());
            assignments.insert(id, decode(&row)?);
        }
        Ok(assignments)
    }
}

async fn exists(conn: &Connection, sql: &str, name: &str) -> Result<bool> {
    Ok(conn.query(sql, [name]).await?.next().await?.is_some())
}

fn validate_name(name: &str) -> Result<()> {
    if matches!(name, "" | "." | "..")
        || name.trim() != name
        || name.contains(['/', '\\'])
        || name.chars().any(char::is_control)
    {
        return Err(Error::InvalidName);
    }
    Ok(())
}

impl Package {
    fn validate(&self) -> Result<&str> {
        validate_name(&self.name)?;
        let folder = self.folder.to_str().ok_or(Error::InvalidFolder)?;
        if !self.folder.is_absolute()
            || folder.chars().any(char::is_control)
            || self.folder.components().any(|c| c == Component::ParentDir)
        {
            return Err(Error::InvalidFolder);
        }
        Ok(folder)
    }
}

fn decode(row: &Row) -> Result<Package> {
    let package = Package {
        name: row.get(0).map_err(|_| Error::Corrupt)?,
        folder: PathBuf::from(row.get::<String>(1)?),
        priority: i32::try_from(row.get::<i64>(2)?).map_err(|_| Error::Corrupt)?,
    };
    package.validate().map_err(|_| Error::Corrupt)?;
    Ok(package)
}

pub(crate) fn local_name(path: &Path) -> Result<&str> {
    let name = path.to_str().ok_or(Error::InvalidPath)?;
    if name.is_empty()
        || name == ":memory:"
        || name.starts_with("file:")
        || name.contains(['?', '#', '\0'])
        || name.contains("://")
    {
        return Err(Error::InvalidPath);
    }
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => Ok(name),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            for suffix in ["-wal", "-shm", "-journal"] {
                if Path::new(&format!("{name}{suffix}"))
                    .try_exists()
                    .map_err(|_| Error::InvalidPath)?
                {
                    return Err(Error::InvalidPath);
                }
            }
            Ok(name)
        }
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
    let expected: &[&str] = match version {
        0 => &[],
        1 => &[BINDINGS, NAMES, PACKAGES],
        2 => &[BINDING_NAMES, BINDINGS, NAMES, PACKAGES],
        _ => return Err(Error::InvalidSchema),
    };
    let mut schema = conn
        .query("SELECT sql FROM sqlite_schema ORDER BY name", ())
        .await?;
    for &statement in expected {
        let row = schema.next().await?.ok_or(Error::InvalidSchema)?;
        if row.get::<String>(0)? != statement {
            return Err(Error::InvalidSchema);
        }
    }
    if schema.next().await?.is_some() {
        return Err(Error::InvalidSchema);
    }
    drop(schema);
    if version == 0 {
        for statement in [PACKAGES, NAMES, BINDINGS] {
            conn.execute(statement, ()).await?;
        }
    }
    if version < 2 {
        conn.execute(BINDING_NAMES, ()).await?;
        conn.execute("PRAGMA user_version = 2", ()).await?;
    }
    Ok(())
}
