use jd_download::{
    checkpoint::JobId,
    packages::{Error, Package, Packages},
};
use std::{collections::HashMap, path::Path};
use tempfile::tempdir;
use turso::Builder;

type Result = std::result::Result<(), Box<dyn std::error::Error>>;

fn package(name: &str, folder: &Path, priority: i32) -> Package {
    Package {
        name: name.to_owned(),
        folder: folder.to_owned(),
        priority,
    }
}

#[tokio::test]
async fn priorities_and_name_ties_survive_reopen() -> Result {
    let dir = tempdir()?;
    let path = dir.path().join("packages.db");
    let packages = Packages::open(&path).await?;
    assert_eq!(packages.list().await?, Vec::<Package>::new());
    assert!(packages.assignments().await?.is_empty());
    let first = package("Z", dir.path(), i32::MAX);
    let second = package("A", dir.path(), 0);
    let third = package("B", dir.path(), 0);
    let last = package("Déjà vu", &dir.path().join("new folder"), i32::MIN);
    for item in [&last, &third, &first, &second] {
        packages.add(item).await?;
    }
    let expected = [first, second, third, last];
    assert_eq!(packages.list().await?, expected);
    drop(packages);
    let reopened = Packages::open(&path).await?;
    assert_eq!(reopened.list().await?, expected);
    Ok(())
}

#[tokio::test]
async fn duplicate_and_missing_labels_leave_existing_assignments_intact() -> Result {
    let dir = tempdir()?;
    let path = dir.path().join("packages.db");
    let packages = Packages::open(&path).await?;
    let original = package("A's files", dir.path(), -1);
    let other = package("Other", &dir.path().join("second"), 1);
    packages.add(&original).await?;
    packages.add(&other).await?;
    let id = JobId(42);
    let another = JobId(u64::MAX);
    packages.bind(id, &original.name).await?;
    packages.bind(another, &original.name).await?;
    packages.bind(another, &original.name).await?;
    let duplicate = package(&original.name, &other.folder, 2);
    assert_eq!(packages.add(&duplicate).await, Err(Error::Duplicate));
    assert_eq!(packages.bind(id, "missing").await, Err(Error::Missing));
    assert_eq!(
        packages.bind(JobId(9), "missing").await,
        Err(Error::Missing)
    );
    let bindings = packages.assignments().await?;
    assert_eq!(bindings.len(), 2);
    assert_eq!(bindings.get(&id), Some(&original));
    assert_eq!(bindings.get(&another), Some(&original));
    packages.bind(id, &other.name).await?;
    drop(packages);
    let reopened = Packages::open(&path).await?;
    assert_eq!(
        reopened.assignments().await?,
        HashMap::from([(id, other), (another, original)])
    );
    Ok(())
}

#[tokio::test]
async fn invalid_names_and_folders_are_not_persisted() -> Result {
    let dir = tempdir()?;
    let packages = Packages::open(&dir.path().join("packages.db")).await?;
    for name in [
        "",
        "  ",
        " leading",
        "trailing ",
        ".",
        "..",
        "a/b",
        "a\\b",
        "a\0b",
        "a\nb",
    ] {
        assert_eq!(
            packages.add(&package(name, dir.path(), 0)).await,
            Err(Error::InvalidName)
        );
        assert_eq!(packages.bind(JobId(1), name).await, Err(Error::InvalidName));
    }
    for folder in [
        Path::new("relative").to_owned(),
        dir.path().join("../other"),
        dir.path().join("bad\0folder"),
        dir.path().join("bad\nfolder"),
    ] {
        assert_eq!(
            packages.add(&package("ok", &folder, 0)).await,
            Err(Error::InvalidFolder)
        );
    }
    assert_eq!(packages.list().await?, Vec::<Package>::new());
    assert!(packages.assignments().await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn rejects_nonlocal_targets_and_foreign_schema() -> Result {
    for path in [
        "",
        ":memory:",
        "file:packages.db",
        "packages.db?mode=memory",
    ] {
        assert!(matches!(
            Packages::open(Path::new(path)).await,
            Err(Error::InvalidPath)
        ));
    }
    let dir = tempdir()?;
    let path = dir.path().join("foreign.db");
    let db = Builder::new_local(path.to_str().ok_or("invalid path")?)
        .build()
        .await?;
    let conn = db.connect()?;
    conn.execute("CREATE TABLE unrelated (id INTEGER PRIMARY KEY)", ())
        .await?;
    assert!(matches!(
        Packages::open(&path).await,
        Err(Error::InvalidSchema)
    ));
    let mut rows = conn.query("SELECT name FROM sqlite_schema", ()).await?;
    assert_eq!(
        rows.next()
            .await?
            .ok_or("missing table")?
            .get::<String>(0)?,
        "unrelated"
    );
    assert!(rows.next().await?.is_none());
    Ok(())
}

#[tokio::test]
async fn rejects_invalid_stored_priority_and_orphan_binding() -> Result {
    let dir = tempdir()?;
    let path = dir.path().join("packages.db");
    let packages = Packages::open(&path).await?;
    packages.add(&package("files", dir.path(), 0)).await?;
    packages.bind(JobId(1), "files").await?;
    drop(packages);
    let db = Builder::new_local(path.to_str().ok_or("invalid path")?)
        .build()
        .await?;
    let conn = db.connect()?;
    conn.execute("UPDATE packages SET priority = 2147483648", ())
        .await?;
    let reopened = Packages::open(&path).await?;
    assert_eq!(reopened.list().await, Err(Error::Corrupt));
    assert_eq!(reopened.assignments().await, Err(Error::Corrupt));
    conn.execute("DELETE FROM packages", ()).await?;
    assert_eq!(reopened.assignments().await, Err(Error::Corrupt));
    Ok(())
}
