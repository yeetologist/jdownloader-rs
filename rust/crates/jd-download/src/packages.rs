use crate::checkpoint::JobId;
use std::{
    collections::HashMap,
    fmt, fs, io,
    path::{Component, Path, PathBuf},
};
use turso::{Builder, Connection, Database, Row, transaction::TransactionBehavior};

const PACKAGES: &str = "CREATE TABLE packages (name TEXT NOT NULL, folder TEXT NOT NULL, \
    priority INTEGER NOT NULL) STRICT";
const NAMES: &str = "CREATE UNIQUE INDEX package_names ON packages (name)";
const BINDINGS: &str =
    "CREATE TABLE package_bindings (job INTEGER PRIMARY KEY, name TEXT NOT NULL) STRICT";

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
pub struct Packages(Database);

impl Packages {
    pub async fn open(path: &Path) -> Result<Self> {
        let db = Builder::new_local(local_name(path)?).build().await?;
        let mut conn = db.connect()?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        if let Err(error) = initialize(&tx).await {
            tx.finish().await?;
            return Err(error);
        }
        tx.commit().await?;
        Ok(Self(db))
    }

    pub async fn add(&self, package: &Package) -> Result<()> {
        let folder = package.validate()?;
        let changed = self
            .0
            .connect()?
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

    pub async fn list(&self) -> Result<Vec<Package>> {
        let conn = self.0.connect()?;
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
        let changed = self.0.connect()?.execute(
            "INSERT INTO package_bindings (job, name) SELECT ?, name FROM packages WHERE name = ? \
             ON CONFLICT(job) DO UPDATE SET name = excluded.name",
            (id.0.cast_signed(), name),
        ).await?;
        if changed == 0 {
            return Err(Error::Missing);
        }
        Ok(())
    }

    pub async fn assignments(&self) -> Result<HashMap<JobId, Package>> {
        let conn = self.0.connect()?;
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

fn local_name(path: &Path) -> Result<&str> {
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
    let mut schema = conn
        .query("SELECT sql FROM sqlite_schema ORDER BY name", ())
        .await?;
    match version {
        0 if schema.next().await?.is_none() => {
            drop(schema);
            for statement in [PACKAGES, NAMES, BINDINGS, "PRAGMA user_version = 1"] {
                conn.execute(statement, ()).await?;
            }
        }
        1 => {
            for expected in [BINDINGS, NAMES, PACKAGES] {
                let row = schema.next().await?.ok_or(Error::InvalidSchema)?;
                if row.get::<String>(0)? != expected {
                    return Err(Error::InvalidSchema);
                }
            }
            if schema.next().await?.is_some() {
                return Err(Error::InvalidSchema);
            }
        }
        _ => return Err(Error::InvalidSchema),
    }
    Ok(())
}
